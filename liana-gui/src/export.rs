use std::{
    collections::{BTreeSet, HashMap},
    fmt::Display,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    str::FromStr,
    sync::{Arc, Mutex},
    time,
};

use bip138::{
    backend::{DerivationPath, PublicKey},
    descriptor::dpk_to_root_pk,
    Content, Decrypted, EncryptedBackup, ToPayload, Warning,
};
use tokio::sync::mpsc::{channel, unbounded_channel, Sender, UnboundedReceiver, UnboundedSender};

use async_hwi::bitbox::api::btc::Fingerprint;
use chrono::{DateTime, Duration, Utc};
use liana::{
    descriptors::{bip341_nums, LianaDescriptor},
    miniscript::{
        bitcoin::{
            bip32::{ChildNumber, Xpub},
            Amount, Network, Psbt, Txid,
        },
        descriptor::DescriptorXKey,
        DescriptorPublicKey,
    },
};
use lianad::{
    bip329::{error::ExportError, Labels},
    commands::LabelItem,
};
use tokio::{
    task::{JoinError, JoinHandle},
    time::sleep,
};

use iced::futures::{SinkExt, Stream};

use crate::{
    app::{
        cache::Cache,
        settings::{self, update_settings_file, LianaSettings, SettingsError, WalletSettings},
        view,
        wallet::Wallet,
        Config,
    },
    backup::{
        self,
        bip139::{Bip139Backup, Bip139Network},
    },
    daemon::{
        model::{HistoryCursor, HistoryTransaction},
        Daemon, DaemonBackend, DaemonError,
    },
    device::save_device,
    dir::{LianaDirectory, NetworkDirectory},
    node::bitcoind::Bitcoind,
    services::connect::client::backend::DEFAULT_LIMIT,
};

const DUMP_LABELS_LIMIT: u32 = 100;

macro_rules! send_progress {
    ($sender:ident, $progress:ident) => {
        if let Err(e) = $sender.send(Progress::$progress) {
            tracing::error!("ImportExport fail to send msg: {}", e);
        }
    };
    ($sender:ident, $progress:ident($val:expr)) => {
        if let Err(e) = $sender.send(Progress::$progress($val)) {
            tracing::error!("ImportExport fail to send msg: {}", e);
        }
    };
}

async fn open_file_write(path: &Path) -> Result<File, Error> {
    let dir = path.parent().ok_or(Error::NoParentDir)?;
    if !dir.exists() {
        fs::create_dir_all(dir)?;
    }
    let file = File::create(path)?;
    Ok(file)
}

#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum ImportExportMessage {
    Open,
    Progress(Progress),
    TimedOut,
    UserStop,
    Path(Option<PathBuf>),
    Close,
    Overwrite,
    Ignore,
    UpdateAliases(HashMap<Fingerprint, settings::KeySetting>),
    Xpub(String),
}

impl From<ImportExportMessage> for view::Message {
    fn from(value: ImportExportMessage) -> Self {
        Self::ImportExport(value)
    }
}

#[derive(Debug, PartialEq)]
pub enum ImportExportState {
    Init,
    ChoosePath,
    Path(PathBuf),
    Started,
    Progress(f32),
    TimedOut,
    Aborted,
    Ended,
    Closed,
}

#[derive(Debug, Clone)]
pub enum Error {
    Io(String),
    HandleLost,
    UnexpectedEnd,
    JoinError(String),
    ChannelLost,
    NoParentDir,
    Daemon(String),
    DaemonMissing,
    ParsePsbt,
    ParseDescriptor,
    Bip329Export(String),
    BackupImport(String),
    ImportDevices(SettingsError),
    Backup(backup::Error),
    EncryptedBackup(bip138::Error),
    EncryptionFailed,
    ParseXpub,
    XpubNetwork,
    TxidNotMatch,
    InsanePsbt,
    OutpointNotOwned,
    UnknownFormat,
}

impl Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io(e) => write!(f, "ImportExport Io Error: {e}"),
            Error::HandleLost => write!(f, "ImportExport: subprocess handle lost"),
            Error::UnexpectedEnd => write!(f, "ImportExport: unexpected end of the process"),
            Error::JoinError(e) => write!(f, "ImportExport fail to handle.join(): {e} "),
            Error::ChannelLost => write!(f, "ImportExport: the channel have been closed"),
            Error::NoParentDir => write!(f, "ImportExport: there is no parent dir"),
            Error::Daemon(e) => write!(f, "ImportExport daemon error: {e}"),
            Error::DaemonMissing => write!(f, "ImportExport: the daemon is missing"),
            Error::ParsePsbt => write!(f, "ImportExport: fail to parse PSBT"),
            Error::ParseDescriptor => write!(f, "ImportExport: fail to parse descriptor"),
            Error::Bip329Export(e) => write!(f, "Bip329Export: {e}"),
            Error::BackupImport(e) => write!(f, "BackupImport: {e}"),
            Error::ImportDevices(e) => write!(f, "Failed to import the signing devices: {e}"),
            Error::Backup(e) => write!(f, "Backup: {e}"),
            Error::ParseXpub => write!(f, "Failed to parse Xpub from file"),
            Error::XpubNetwork => write!(f, "Xpub is for another network"),
            Error::TxidNotMatch => write!(f, "The imported PSBT txid doesn't match this PSBT"),
            Error::InsanePsbt => write!(f, "The Psbt is not sane"),
            Error::OutpointNotOwned => write!(
                f,
                "Import failed. The PSBT either doesn't belong to the wallet or has already been spent."
            ),
            Error::EncryptedBackup(e) => write!(f, "Failed to encrypt backup: {e:?}"),
            Error::UnknownFormat => write!(f, "Format of the file unknown"),
            Error::EncryptionFailed => write!(f, "Encryption failed, please contact Wizarsardine team.")
        }
    }
}

#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum ImportExportType {
    Transactions,
    ExportPsbt(String),
    ExportXpub(String),
    ExportEncryptedDescriptor {
        descriptor: Box<LianaDescriptor>,
        store_common_paths: bool,
    },
    ExportProcessBackup {
        datadir: LianaDirectory,
        network: Network,
        wallet: Arc<Wallet>,
        encrypt: bool,
    },
    ImportBackup {
        network_dir: NetworkDirectory,
        wallet: Arc<Wallet>,
        overwrite_labels: Option<Sender<bool>>,
        overwrite_aliases: Option<Sender<bool>>,
    },
    FromBackup(Network),
    Descriptor(LianaDescriptor),
    ExportLabels,
    ImportPsbt(Option<Txid>),
    ImportXpub(Network),
    ImportXpubs(Network),
    ImportDescriptor(Network),
}

impl ImportExportType {
    pub fn end_message(&self) -> String {
        match self {
            ImportExportType::Transactions
            | ImportExportType::ExportPsbt(_)
            | ImportExportType::Descriptor(_)
            | ImportExportType::ExportProcessBackup { .. }
            | ImportExportType::ExportXpub(_)
            | ImportExportType::ExportEncryptedDescriptor { .. }
            | ImportExportType::ExportLabels => crate::t!("export-success"),
            ImportExportType::ImportBackup { .. }
            | ImportExportType::ImportPsbt(_)
            | ImportExportType::ImportXpub(_)
            | ImportExportType::ImportXpubs(_)
            | ImportExportType::FromBackup(_)
            | ImportExportType::ImportDescriptor(_) => crate::t!("import-success"),
        }
    }
}

impl From<JoinError> for Error {
    fn from(value: JoinError) -> Self {
        Error::JoinError(format!("{value:?}"))
    }
}

impl From<std::io::Error> for Error {
    fn from(value: std::io::Error) -> Self {
        Error::Io(format!("{value:?}"))
    }
}

impl From<DaemonError> for Error {
    fn from(value: DaemonError) -> Self {
        Error::Daemon(format!("{value:?}"))
    }
}

impl From<ExportError> for Error {
    fn from(value: ExportError) -> Self {
        Error::Bip329Export(format!("{value:?}"))
    }
}

impl From<bip138::Error> for Error {
    fn from(value: bip138::Error) -> Self {
        Error::EncryptedBackup(value)
    }
}

#[derive(Debug)]
pub enum Status {
    Init,
    Running,
    Stopped,
}

#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)]
pub enum Progress {
    Started(Arc<Mutex<JoinHandle<()>>>),
    Progress(f32),
    Ended,
    Finished,
    Error(Error),
    None,
    Psbt(Psbt),
    Descriptor(LianaDescriptor),
    Xpub(String),
    Xpubs(Vec<Xpub>),
    LabelsConflict(Sender<bool>),
    KeyAliasesConflict(Sender<bool>),
    UpdateAliases(HashMap<Fingerprint, settings::KeySetting>),
    WalletFromBackup(
        (
            LianaDescriptor,
            Option<Network>,
            HashMap<Fingerprint, settings::KeySetting>,
            Option<Bip139Backup>,
        ),
    ),
    EncryptedFile(Vec<u8>),
}

pub struct Export {
    pub receiver: UnboundedReceiver<Progress>,
    pub sender: Option<UnboundedSender<Progress>>,
    pub handle: Option<Arc<Mutex<JoinHandle<()>>>>,
    pub daemon: Option<Arc<dyn Daemon + Sync + Send>>,
    pub path: Box<PathBuf>,
    pub export_type: ImportExportType,
}

impl Export {
    pub fn new(
        daemon: Option<Arc<dyn Daemon + Sync + Send>>,
        path: Box<PathBuf>,
        export_type: ImportExportType,
    ) -> Self {
        let (sender, receiver) = unbounded_channel();
        Export {
            receiver,
            sender: Some(sender),
            handle: None,
            daemon,
            path,
            export_type,
        }
    }

    pub async fn export_logic(
        export_type: ImportExportType,
        sender: UnboundedSender<Progress>,
        daemon: Option<Arc<dyn Daemon + Sync + Send>>,
        path: PathBuf,
    ) {
        if let Err(e) = match export_type {
            ImportExportType::Transactions => export_transactions(&sender, daemon, path).await,
            ImportExportType::ExportPsbt(str) => export_string(&sender, path, str).await,
            ImportExportType::Descriptor(descriptor) => {
                export_descriptor(&sender, path, descriptor).await
            }
            ImportExportType::ExportLabels => export_labels(&sender, daemon, path).await,
            ImportExportType::ImportPsbt(txid) => import_psbt(daemon, &sender, path, txid).await,
            ImportExportType::ImportXpub(network) => import_xpub(&sender, path, network).await,
            ImportExportType::ImportXpubs(network) => {
                import_bare_xpubs(&sender, path, network).await
            }
            ImportExportType::ImportDescriptor(network) => {
                import_descriptor(&sender, path, network).await
            }
            ImportExportType::ExportEncryptedDescriptor {
                descriptor,
                store_common_paths,
            } => export_encrypted_descriptor(&sender, path, *descriptor, store_common_paths).await,
            ImportExportType::ExportXpub(xpub_str) => export_string(&sender, path, xpub_str).await,
            ImportExportType::ExportProcessBackup {
                datadir,
                network,
                wallet,
                encrypt,
            } => {
                app_backup_export(
                    datadir,
                    network,
                    wallet,
                    encrypt,
                    daemon.clone().expect("cannot fail"),
                    path,
                    &sender,
                )
                .await
            }
            ImportExportType::ImportBackup {
                network_dir,
                wallet,
                ..
            } => import_backup(&network_dir, wallet, &sender, path, daemon).await,
            ImportExportType::FromBackup(network) => from_backup(&sender, path, network).await,
        } {
            if let Err(e) = sender.send(Progress::Error(e)) {
                tracing::error!("Import/Export fail to send msg: {}", e);
            }
        }
    }

    pub async fn start(&mut self) {
        if let (true, Some(sender)) = (self.handle.is_none(), self.sender.take()) {
            let daemon = self.daemon.clone();
            let path = self.path.clone();

            let cloned_sender = sender.clone();
            let export_type = self.export_type.clone();
            let handle = tokio::spawn(async move {
                Self::export_logic(export_type, cloned_sender, daemon, *path).await;
            });
            let handle = Arc::new(Mutex::new(handle));

            let cloned_sender = sender.clone();
            // we send the handle to the GUI so we can kill the thread on timeout
            // or user cancel action
            send_progress!(cloned_sender, Started(handle.clone()));
            self.handle = Some(handle);
        } else {
            tracing::error!("ExportState can start only once!");
        }
    }
    pub fn state(&self) -> Status {
        match (&self.sender, &self.handle) {
            (Some(_), None) => Status::Init,
            (None, Some(_)) => Status::Running,
            (None, None) => Status::Stopped,
            _ => unreachable!(),
        }
    }
}

pub fn export_subscription(
    daemon: Option<Arc<dyn Daemon + Sync + Send>>,
    path: PathBuf,
    export_type: ImportExportType,
) -> impl Stream<Item = Progress> {
    use iced::futures::channel::mpsc::Sender;
    iced::stream::channel(100, move |mut output: Sender<Progress>| async move {
        let mut state = Export::new(daemon, Box::new(path), export_type);
        loop {
            match state.state() {
                Status::Init => {
                    state.start().await;
                }
                Status::Stopped => {
                    break;
                }
                Status::Running => {}
            }
            let msg = state.receiver.try_recv();
            let disconnected = match msg {
                Ok(m) => {
                    if let Err(e) = output.send(m).await {
                        tracing::error!("export_subscription() fail to send message: {}", e);
                    }
                    continue;
                }
                Err(e) => match e {
                    tokio::sync::mpsc::error::TryRecvError::Empty => false,
                    tokio::sync::mpsc::error::TryRecvError::Disconnected => true,
                },
            };

            let handle = match state.handle.take() {
                Some(h) => h,
                None => {
                    if let Err(e) = output.send(Progress::Error(Error::HandleLost)).await {
                        tracing::error!("export_subscription() fail to send message: {}", e);
                    }
                    continue;
                }
            };
            let msg = {
                let h = handle.lock().expect("should not fail");
                if h.is_finished() {
                    Some(Progress::Finished)
                } else if disconnected {
                    Some(Progress::Error(Error::ChannelLost))
                } else {
                    None
                }
            };
            if let Some(msg) = msg {
                if let Err(e) = output.send(msg).await {
                    tracing::error!("export_subscription() fail to send message: {}", e);
                }
                continue;
            }
            state.handle = Some(handle);

            sleep(time::Duration::from_millis(100)).await;
        }
    })
}

/// The label of a transaction as displayed in the transactions list, as a quoted CSV field.
fn csv_label(label: &liana::label::Label) -> String {
    match label.value() {
        Some(label) if !label.is_empty() => format!("\"{}\"", label.replace('"', "\"\"")),
        _ => String::new(),
    }
}

pub async fn export_transactions(
    sender: &UnboundedSender<Progress>,
    daemon: Option<Arc<dyn Daemon + Sync + Send>>,
    path: PathBuf,
) -> Result<(), Error> {
    let daemon = daemon.ok_or(Error::DaemonMissing)?;
    let mut file = open_file_write(&path).await?;

    let header = "Date,Label,Value,Fee,Txid,Block\n";
    file.write_all(header.as_bytes())?;

    // look 2 hour forward
    // https://github.com/bitcoin/bitcoin/blob/62bd61de110b057cbfd6e31e4d0b727d93119c72/src/chain.h#L29
    let end = ((Utc::now() + Duration::hours(2)).timestamp()) as u32;
    let total_txs = daemon
        .list_confirmed_txs(0, end, u32::MAX as u64)
        .await?
        .transactions
        .len();

    if total_txs == 0 {
        send_progress!(sender, Ended);
    } else {
        send_progress!(sender, Progress(5.0));
    }

    let limit = match daemon.backend() {
        DaemonBackend::RemoteBackend => DEFAULT_LIMIT as u64,
        _ => u32::MAX as u64,
    };

    // store txs in a map to avoid duplicates
    let mut map = HashMap::<Txid, HistoryTransaction>::new();
    let mut cursor: Option<HistoryCursor> = None;

    loop {
        let (before, before_txid) = match cursor {
            Some(cursor) => (cursor.time, Some(cursor.txid)),
            None => (end, None),
        };
        let page = daemon.list_history_page(before, before_txid, limit).await?;
        for tx in page.txs {
            map.insert(tx.txid, tx);
        }
        if !map.is_empty() {
            let progress = (map.len() as f32) / (total_txs as f32) * 80.0;
            send_progress!(sender, Progress(progress));
        }
        match page.next_cursor {
            Some(next) => cursor = Some(next),
            None => break,
        }
    }

    let mut txs: Vec<_> = map.into_values().collect();
    txs.sort_by(|a, b| b.compare(a));

    for tx in txs {
        let date_time = tx
            .time
            .map(|t| {
                let mut str = DateTime::from_timestamp(t as i64, 0)
                    .expect("bitcoin timestamp")
                    .to_rfc3339();
                //str has the form `1996-12-19T16:39:57-08:00`
                //                            ^        ^^^^^^
                //          replace `T` by ` `|           | drop this part
                str = str.replace("T", " ");
                str[0..(str.len() - 6)].to_string()
            })
            .unwrap_or("".to_string());

        let label = csv_label(&tx.label());
        let txid = tx.txid.to_string();
        let fee = tx.wallet_tx.fee().unwrap_or(Amount::ZERO).to_sat() as i128;
        let mut inputs_amount = 0;
        tx.coins.iter().for_each(|(_, coin)| {
            inputs_amount += coin.amount.to_sat() as i128;
        });
        let incoming_amount: Amount = tx
            .wallet_tx
            .owned_outputs
            .iter()
            .map(|coin| coin.amount)
            .sum();
        let value = incoming_amount.to_sat() as i128 - inputs_amount;
        let value = value as f64 / 100_000_000.0;
        let fee = fee as f64 / 100_000_000.0;
        let block = tx.height.map(|h| h.to_string()).unwrap_or("".to_string());
        let fee = if fee != 0.0 {
            fee.to_string()
        } else {
            "".into()
        };

        let line = format!("{date_time},{label},{value},{fee},{txid},{block}\n");
        file.write_all(line.as_bytes())?;
    }
    send_progress!(sender, Progress(100.0));
    send_progress!(sender, Ended);
    Ok(())
}

pub async fn export_descriptor(
    sender: &UnboundedSender<Progress>,
    path: PathBuf,
    descriptor: LianaDescriptor,
) -> Result<(), Error> {
    let mut file = open_file_write(&path).await?;

    let descr_string = descriptor.to_string();
    file.write_all(descr_string.as_bytes())?;
    send_progress!(sender, Progress(100.0));
    send_progress!(sender, Ended);

    Ok(())
}

pub async fn export_string(
    sender: &UnboundedSender<Progress>,
    path: PathBuf,
    str: String,
) -> Result<(), Error> {
    let mut file = open_file_write(&path).await?;
    file.write_all(str.as_bytes())?;
    send_progress!(sender, Progress(100.0));
    send_progress!(sender, Ended);
    Ok(())
}

pub async fn export_encrypted_descriptor(
    sender: &UnboundedSender<Progress>,
    path: PathBuf,
    descr: LianaDescriptor,
    store_common_paths: bool,
) -> Result<(), Error> {
    let descriptor = descr.descriptor();
    let bytes = EncryptedBackup::new()
        .set_payload(descriptor)?
        .set_store_common_paths(store_common_paths)
        .encrypt()?
        .bytes;

    send_progress!(sender, Progress(30.0));
    // verify we can decrypt with any keys from the descriptor
    for key in descr.spendable_keys() {
        let decrypted = EncryptedBackup::new()
            .set_encrypted_payload(&bytes)
            .map_err(|_| Error::EncryptionFailed)?
            .set_keys(vec![
                // NOTE: spendable keys are always xpubs with an origin, this cannot fail
                dpk_to_root_pk(&key).map_err(|_| Error::EncryptionFailed)?,
            ])
            .decrypt()
            .map_err(|_| Error::EncryptionFailed)?;
        match decrypted.as_slice() {
            [Decrypted::Descriptor(d)] if descr.to_string() == d.to_string() => {}
            _ => return Err(Error::EncryptionFailed),
        }
    }

    // verify we can NOT decrypt w/ unspendable key or BIP341 NUMS
    if let Some(unspendable) = descr.process_unspendable_key() {
        let unspendable = dpk_to_root_pk(&unspendable).map_err(|_| Error::EncryptionFailed)?;
        let encrypted = EncryptedBackup::new()
            .set_encrypted_payload(&bytes)
            .map_err(|_| Error::EncryptionFailed)?
            .set_keys(vec![unspendable]);
        if encrypted.decrypt().is_ok() {
            return Err(Error::EncryptionFailed);
        }
    }
    let nums = bip341_nums();
    let encrypted = EncryptedBackup::new()
        .set_encrypted_payload(&bytes)
        .map_err(|_| Error::EncryptionFailed)?
        .set_keys(vec![nums]);
    if encrypted.decrypt().is_ok() {
        return Err(Error::EncryptionFailed);
    }

    let mut file = open_file_write(&path).await?;
    file.write_all(&bytes)?;
    send_progress!(sender, Progress(100.0));
    send_progress!(sender, Ended);
    Ok(())
}

pub async fn import_psbt(
    daemon: Option<Arc<dyn Daemon + Sync + Send>>,
    sender: &UnboundedSender<Progress>,
    path: PathBuf,
    txid: Option<Txid>,
) -> Result<(), Error> {
    let mut file = File::open(&path)?;
    let daemon = daemon.ok_or(Error::DaemonMissing)?;

    let descr = daemon.get_info().await?.descriptors.main;

    let mut psbt_str = String::new();
    file.read_to_string(&mut psbt_str)?;
    psbt_str = psbt_str.trim().to_string();

    let psbt = Psbt::from_str(&psbt_str).map_err(|_| Error::ParsePsbt)?;
    send_progress!(sender, Progress(50.0));
    descr
        .partial_spend_info(&psbt)
        .map_err(|_| Error::InsanePsbt)?;

    if let Some(txid) = &txid {
        if psbt.unsigned_tx.compute_txid() != *txid {
            return Err(Error::TxidNotMatch);
        }
    }

    let e = daemon.update_spend_tx(&psbt).await;
    if let (None, Err(error)) = (txid, &e) {
        if let DaemonError::Unexpected(e) = error {
            if e.contains("Unknown outpoint") {
                return Err(Error::OutpointNotOwned);
            } else {
                return Err(Error::Daemon(error.to_string()));
            }
        }
    } else {
        e?;
    }
    send_progress!(sender, Psbt(psbt));

    send_progress!(sender, Progress(100.0));
    Ok(())
}

pub async fn import_descriptor(
    sender: &UnboundedSender<Progress>,
    path: PathBuf,
    required_network: Network,
) -> Result<(), Error> {
    let Some(descr_str) = read_or_forward_encrypted(sender, path)? else {
        // read_of_forward_encrypted already sent the descriptor
        return Ok(());
    };
    let descr_str = descr_str.trim();

    let descriptor = if let Ok(d) = LianaDescriptor::from_str(descr_str) {
        Some(d)
    } else {
        backup::read(descr_str).ok().and_then(|(b, _)| {
            if b.accounts.len() == 1 {
                b.accounts[0].liana_descriptor()
            } else {
                None
            }
        })
    };
    let descriptor = descriptor.ok_or(Error::ParseDescriptor)?;

    let mainnet = descriptor.all_xpubs_net_is(Network::Bitcoin);
    let required_mainnet = required_network == Network::Bitcoin;
    if mainnet != required_mainnet {
        return Err(Error::BackupImport(
            "Descriptor is for wrong network".to_string(),
        ));
    }

    send_progress!(sender, Progress(100.0));
    send_progress!(sender, Descriptor(descriptor));
    Ok(())
}

pub async fn import_xpub(
    sender: &UnboundedSender<Progress>,
    path: PathBuf,
    network: Network,
) -> Result<(), Error> {
    let mut file = File::open(path)?;

    let mut xpub_str = String::new();
    file.read_to_string(&mut xpub_str)?;
    let xpub_str = xpub_str.trim().to_string();

    let (descriptor_pubkey, key) =
        if let Some(DescriptorPublicKey::XPub(key)) = parse_raw_xpub(&xpub_str) {
            (DescriptorPublicKey::XPub(key.clone()), key)
        } else if let Some(DescriptorPublicKey::XPub(key)) =
            parse_coldcard_xpub_json(&xpub_str, network)?
        {
            (DescriptorPublicKey::XPub(key.clone()), key)
        } else if let Some(DescriptorPublicKey::XPub(key)) = parse_coldcard_xpub_ccxp(&xpub_str) {
            (DescriptorPublicKey::XPub(key.clone()), key)
        } else {
            return Err(Error::ParseXpub);
        };
    let xpub_str = descriptor_pubkey.to_string();

    let valid = if network == Network::Bitcoin {
        key.xkey.network == Network::Bitcoin.into()
    } else {
        key.xkey.network == Network::Testnet.into()
    };
    if valid {
        send_progress!(sender, Progress(100.0));
        send_progress!(sender, Xpub(xpub_str));
    } else {
        return Err(Error::XpubNetwork);
    }

    Ok(())
}

pub async fn import_bare_xpubs(
    sender: &UnboundedSender<Progress>,
    path: PathBuf,
    network: Network,
) -> Result<(), Error> {
    let mut file = File::open(path)?;

    let mut content = String::new();
    file.read_to_string(&mut content)?;
    let content = content.trim();

    let xpubs = match parse_raw_xpub(content) {
        Some(DescriptorPublicKey::XPub(key)) => BTreeSet::from([key.xkey]),
        _ => parse_json_xpubs(content)
            .into_iter()
            .map(|key| key.xkey)
            .collect(),
    };
    if xpubs.is_empty() {
        return Err(Error::ParseXpub);
    }
    let xpubs: Vec<_> = xpubs
        .into_iter()
        .filter(|xpub| xpub.network == network.into())
        .collect();
    if xpubs.is_empty() {
        return Err(Error::XpubNetwork);
    }

    send_progress!(sender, Progress(100.0));
    send_progress!(sender, Xpubs(xpubs));
    Ok(())
}

pub fn parse_raw_xpub(raw_xpub: &str) -> Option<DescriptorPublicKey> {
    DescriptorPublicKey::from_str(raw_xpub).ok()
}

// NOTE: this function is intended to import xpub that have been exported from a coldcard device
// via this menu: Advanced/Tools => Export Wallet => Generic JSON (Any Edge firmware)
pub fn parse_coldcard_xpub_json(
    coldcard_xpub: &str,
    network: Network,
) -> Result<Option<DescriptorPublicKey>, Error> {
    let keys: Vec<_> = parse_json_xpubs(coldcard_xpub)
        .into_iter()
        .filter(|key| {
            // BIP48 p2wsh: m/48'/coin'/account'/2'
            key.origin.as_ref().is_some_and(|(_, path)| {
                matches!(
                    path.as_ref(),
                    [
                        ChildNumber::Hardened { index: 48 },
                        _,
                        _,
                        ChildNumber::Hardened { index: 2 }
                    ]
                )
            })
        })
        .collect();
    if let Some(key) = keys
        .iter()
        .find(|key| (key.xkey.network == Network::Bitcoin.into()) == (network == Network::Bitcoin))
    {
        Ok(Some(DescriptorPublicKey::XPub(key.clone())))
    } else if keys.is_empty() {
        Ok(None)
    } else {
        Err(Error::XpubNetwork)
    }
}

// NOTE: this function is intended to import xpub that have been exported from a coldcard device
// via this menu: Settings => Miniscript => Export XPUB (Edge firmware >= 6.4.0)
pub fn parse_coldcard_xpub_ccxp(coldcard_xpub: &str) -> Option<DescriptorPublicKey> {
    if let serde_json::Value::Object(map) = serde_json::from_str(coldcard_xpub).ok()? {
        let fg_upper = map.get("xfp")?.to_string().to_uppercase().replace("\"", "");
        let fg_lower = fg_upper.clone().to_lowercase();
        let xpub = map.get("p2wsh_key_exp")?.to_string();
        let xpub = xpub.replace("\"", "");
        let xpub = xpub.replace(&fg_upper, &fg_lower);
        return parse_raw_xpub(&xpub);
    }
    None
}

// NOTE: this function collects every xpub of a JSON export, like the Coldcard generic JSON
// (Advanced/Tools => Export Wallet => Generic JSON) or the Coldcard XPUB export (ccxp).
pub fn parse_json_xpubs(json: &str) -> BTreeSet<DescriptorXKey<Xpub>> {
    fn collect(value: &serde_json::Value, xpubs: &mut BTreeSet<DescriptorXKey<Xpub>>) {
        match value {
            serde_json::Value::String(s) => {
                if let Some(DescriptorPublicKey::XPub(key)) = parse_raw_xpub(s) {
                    xpubs.insert(key);
                }
            }
            serde_json::Value::Object(map) => map.values().for_each(|v| collect(v, xpubs)),
            _ => {}
        }
    }
    let mut xpubs = BTreeSet::new();
    if let Ok(value) = serde_json::from_str(json) {
        collect(&value, &mut xpubs);
    }
    xpubs
}

/// Import a backup in an already existing wallet:
///    - Load backup from file
///    - check if networks matches
///    - check if descriptors matches
///    - check if labels can be imported w/o conflict, if conflict ask user to ACK
///    - check if aliases can be imported w/o conflict, if conflict ask user to ACK
///    - update receive and change indexes
///    - parse psbt from backup
///    - import PSBTs
///    - import labels if no conflict or user ACK
///    - update aliases if no conflict or user ACK
pub async fn import_backup(
    network_dir: &NetworkDirectory,
    wallet: Arc<Wallet>,
    sender: &UnboundedSender<Progress>,
    path: PathBuf,
    daemon: Option<Arc<dyn Daemon + Sync + Send>>,
) -> Result<(), Error> {
    let daemon = daemon.ok_or(Error::DaemonMissing)?;

    // TODO: drop after support for restore to liana-connect
    if matches!(daemon.backend(), DaemonBackend::RemoteBackend) {
        return Err(Error::BackupImport(
            "Restore to a Liana-connect backend is not yet supported!".into(),
        ));
    }

    // Load backup from file
    let mut file = File::open(&path)?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    let backup_str = if EncryptedBackup::new().set_encrypted_payload(&bytes).is_ok() {
        decrypt_wallet_backup(&bytes, &wallet.main_descriptor)?
    } else {
        String::from_utf8(bytes)
            .map_err(|_| Error::UnknownFormat)?
            .trim()
            .to_string()
    };

    let backup = match backup::read(&backup_str) {
        Ok((backup, warnings)) => {
            warn_unrestored(&warnings);
            backup
        }
        Err(e) => {
            return Err(Error::BackupImport(e.to_string()));
        }
    };

    // get backend info
    let info = match daemon.get_info().await {
        Ok(info) => info,
        Err(e) => {
            return Err(Error::Daemon(format!("{e:?}")));
        }
    };

    // check if networks matches
    let network = info.network;
    if Network::from(backup.network) != network {
        return Err(Error::BackupImport(
            "The network of the backup don't match the wallet network!".into(),
        ));
    }

    // check if descriptors matches
    let descriptor = info.descriptors.main;
    let account = match backup.accounts.len() {
        0 => {
            return Err(Error::BackupImport(
                "There is no account in the backup!".into(),
            ));
        }
        1 => backup.accounts.first().expect("already checked"),
        _ => {
            return Err(Error::BackupImport(
                "Liana is actually not supporting import of backup with several accounts!".into(),
            ));
        }
    };

    let backup_descriptor = match account.liana_descriptor() {
        Some(d) => d,
        None => {
            return Err(Error::BackupImport(
                "The backup descriptor is not a valid Liana descriptor!".into(),
            ));
        }
    };

    if backup_descriptor != descriptor {
        return Err(Error::BackupImport(
            "The backup descriptor do not match this wallet!".into(),
        ));
    }

    // TODO: check if timestamp matches?

    // check if labels can be imported w/o conflict
    let mut write_labels = true;
    let backup_labels = if let Some(labels) = account.labels.clone() {
        let db_labels = match daemon.get_labels_bip329(0, u32::MAX).await {
            Ok(l) => l,
            Err(_) => {
                return Err(Error::BackupImport("Failed to dump DB labels".into()));
            }
        };

        let labels_map = db_labels.clone().into_map();
        let backup_labels_map = labels.clone().into_map();

        // if there is a conflict, we ask user to ACK before overwrite
        let (ack_sender, mut ack_receiver) = channel(1);
        let mut conflict = false;
        for (k, l) in &backup_labels_map {
            if let Some(lab) = labels_map.get(k) {
                if lab != l {
                    send_progress!(sender, LabelsConflict(ack_sender));
                    conflict = true;
                    break;
                }
            }
        }
        if conflict {
            write_labels = match ack_receiver.recv().await {
                Some(b) => b,
                None => {
                    return Err(Error::BackupImport("Failed to receive labels ACK".into()));
                }
            }
        }

        labels.into_vec()
    } else {
        Vec::new()
    };

    // check if key aliases can be imported w/o conflict
    let mut write_aliases = true;
    let settings = if !account.keys.is_empty() {
        let wallet_settings =
            match WalletSettings::from_file(network_dir, |w| w.wallet_id() == wallet.id()) {
                Ok(Some(s)) => s,
                _ => {
                    return Err(Error::BackupImport("Failed to get App Settings".into()));
                }
            };

        let settings_aliases: HashMap<_, _> = wallet_settings
            .keys
            .clone()
            .into_iter()
            .map(|s| (s.master_fingerprint, s))
            .collect();

        let (ack_sender, mut ack_receiver) = channel(1);
        let mut conflict = false;
        for (fg, key) in &account.key_settings() {
            if let Some(k) = settings_aliases.get(fg) {
                if k.name != key.name || k.provider_key != key.provider_key {
                    send_progress!(sender, KeyAliasesConflict(ack_sender));
                    conflict = true;
                    break;
                }
            }
        }
        if conflict {
            // wait for the user ACK/NACK
            write_aliases = match ack_receiver.recv().await {
                Some(a) => a,
                None => {
                    return Err(Error::BackupImport("Failed to receive aliases ACK".into()));
                }
            };
        }

        Some(settings_aliases)
    } else {
        None
    };

    // update receive & change index
    let db_receive = info.receive_index;
    let i = account.receive_index.unwrap_or(0);
    let receive = if db_receive < i { Some(i) } else { None };

    let db_change = info.change_index;
    let i = account.change_index.unwrap_or(0);
    let change = if db_change < i { Some(i) } else { None };

    if daemon.update_deriv_indexes(receive, change).await.is_err() {
        return Err(Error::BackupImport(
            "Failed to update derivation indexes".into(),
        ));
    }

    // parse PSBTs
    let mut psbts = Vec::new();
    for psbt_str in backup.psbts_of(account) {
        match Psbt::from_str(psbt_str) {
            Ok(p) => {
                psbts.push(p);
            }
            Err(_) => {
                return Err(Error::BackupImport("Failed to parse PSBT".into()));
            }
        }
    }

    // import PSBTs
    for psbt in psbts {
        if daemon.update_spend_tx(&psbt).await.is_err() {
            return Err(Error::BackupImport("Failed to store PSBT".into()));
        }
    }

    // import labels if no conflict or user ACK
    if write_labels {
        let labels: HashMap<LabelItem, Option<String>> = backup_labels
            .into_iter()
            .filter_map(|l| {
                if let Some((item, label)) = LabelItem::from_bip329(&l, network) {
                    Some((item, Some(label)))
                } else {
                    None
                }
            })
            .collect();
        if daemon.update_labels(&labels).await.is_err() {
            return Err(Error::BackupImport("Failed to import labels".into()));
        }
    }

    // update aliases if no conflict or user ACK
    if let (true, Some(mut settings_aliases)) = (write_aliases, settings) {
        for (fingerprint, mut key) in account.key_settings() {
            if let Some(known) = settings_aliases.get(&fingerprint) {
                key.provider_key |= known.provider_key;
            }
            settings_aliases.insert(fingerprint, key);
        }

        if let Err(e) = update_settings_file(network_dir, |mut settings: LianaSettings| {
            if let Some(wallet) = settings
                .wallets
                .iter_mut()
                .find(|w| w.wallet_id() == wallet.id())
            {
                wallet.keys = settings_aliases.clone().into_values().collect();
            }
            settings
        })
        .await
        {
            return Err(Error::BackupImport(format!(
                "Failed to import keys aliases: {e}"
            )));
        } else {
            // Update wallet state
            send_progress!(sender, UpdateAliases(settings_aliases));
        }
    }

    let devices = backup.hardware_wallets(account);
    let airgapped_signers = backup.airgapped_devices(account);
    if !devices.is_empty() || !airgapped_signers.is_empty() {
        update_settings_file(network_dir, |mut settings: LianaSettings| {
            for device in airgapped_signers {
                save_device(&mut settings.devices, device);
            }
            if let Some(wallet) = settings
                .wallets
                .iter_mut()
                .find(|w| w.wallet_id() == wallet.id())
            {
                for device in &devices {
                    if !wallet.hardware_wallets.iter().any(|known| {
                        known.kind == device.kind && known.fingerprint == device.fingerprint
                    }) {
                        wallet.hardware_wallets.push(device.clone());
                    }
                }
            }
            settings
        })
        .await
        .map_err(Error::ImportDevices)?;
    }

    send_progress!(sender, Progress(100.0));
    send_progress!(sender, Ended);
    Ok(())
}

#[derive(Debug)]
pub enum RestoreBackupError {
    Daemon(DaemonError),
    Network,
    InvalidDescriptor,
    WrongDescriptor,
    NoAccount,
    SeveralAccounts,
    LianaConnectNotSupported,
    GetLabels,
    LabelsNotEmpty,
    InvalidPsbt,
}

impl Display for RestoreBackupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RestoreBackupError::Daemon(e) => write!(f, "Daemon error during restore process: {e}"),
            RestoreBackupError::Network => write!(f, "Backup & wallet network don't matches"),
            RestoreBackupError::InvalidDescriptor => write!(f, "The backup descriptor is invalid"),
            RestoreBackupError::WrongDescriptor => {
                write!(f, "Backup & wallet descriptor don't matches")
            }
            RestoreBackupError::NoAccount => write!(f, "There is no account in the backup"),
            RestoreBackupError::SeveralAccounts => {
                write!(f, "There is several accounts in the backup")
            }
            RestoreBackupError::LianaConnectNotSupported => {
                write!(f, "Restore a backup to Liana-connect is not yet supported")
            }
            RestoreBackupError::GetLabels => write!(f, "Fails to get labels during backup restore"),
            RestoreBackupError::LabelsNotEmpty => write!(
                f,
                "Cannot load labels: there is already labels into the database"
            ),
            RestoreBackupError::InvalidPsbt => write!(f, "Psbt is invalid"),
        }
    }
}

impl From<DaemonError> for RestoreBackupError {
    fn from(value: DaemonError) -> Self {
        Self::Daemon(value)
    }
}

/// Read an imported file as text. An encrypted backup is sent as `EncryptedFile` to be decrypted
/// by the caller and `None` is returned.
fn read_or_forward_encrypted(
    sender: &UnboundedSender<Progress>,
    path: PathBuf,
) -> Result<Option<String>, Error> {
    let mut file = File::open(path)?;

    let mut bytes = vec![];
    if let Err(e) = file.read_to_end(&mut bytes) {
        return Err(Error::Io(e.to_string()));
    }

    if EncryptedBackup::new().set_encrypted_payload(&bytes).is_ok() {
        send_progress!(sender, EncryptedFile(bytes));
        send_progress!(sender, Progress(100.0));
        send_progress!(sender, Ended);
        return Ok(None);
    }

    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| Error::UnknownFormat)
}

/// Try to import descriptor/backup from file, several input types are supported:
///    - encrypted file
///    - liana wallet backup
///    - plaintext descriptor
pub async fn from_backup(
    sender: &UnboundedSender<Progress>,
    path: PathBuf,
    required_network: Network,
) -> Result<(), Error> {
    let Some(backup_str) = read_or_forward_encrypted(sender, path)? else {
        return Ok(());
    };

    // try to parse as plaintext descriptor or backup file
    let backup = match backup::read(&backup_str) {
        Ok((b, warnings)) => {
            warn_unrestored(&warnings);
            b
        }
        Err(e) => {
            // try to import as bare descriptor
            let descr = LianaDescriptor::from_str(&backup_str);
            match descr {
                Ok(descr) => {
                    let mainnet = descr.all_xpubs_net_is(Network::Bitcoin);
                    let required_mainnet = required_network == Network::Bitcoin;
                    if mainnet != required_mainnet {
                        return Err(Error::BackupImport(
                            "Descriptor is for wrong network".to_string(),
                        ));
                    }
                    send_progress!(
                        sender,
                        WalletFromBackup((
                            descr,
                            mainnet.then_some(Network::Bitcoin),
                            HashMap::new(),
                            None
                        ))
                    );
                    send_progress!(sender, Progress(100.0));
                    send_progress!(sender, Ended);
                    return Ok(());
                }
                Err(e2) => {
                    return Err(Error::BackupImport(format!(
                        "A backup or descriptor file is expected: {e}, {e2}"
                    )));
                }
            }
        }
    };

    let network = (backup.network == Bip139Network::Bitcoin).then_some(Network::Bitcoin);

    let account = match backup.accounts.len() {
        0 => {
            return Err(Error::BackupImport(
                "There is no account in the backup!".into(),
            ));
        }
        1 => backup.accounts.first().expect("already checked"),
        _ => {
            return Err(Error::BackupImport(
                "Liana is actually not supporting import of backup with several accounts!".into(),
            ));
        }
    };

    let descriptor = match account.liana_descriptor() {
        Some(d) => d,
        None => {
            return Err(Error::BackupImport(
                "The backup descriptor is not a valid Liana descriptor!".into(),
            ));
        }
    };

    let aliases = account.key_settings();

    send_progress!(
        sender,
        WalletFromBackup((descriptor, network, aliases, Some(backup)))
    );
    send_progress!(sender, Progress(100.0));
    send_progress!(sender, Ended);
    Ok(())
}

#[allow(unused)]
/// Import backup data if wallet created from a backup
///    - check if networks matches
///    - check if descriptors matches
///    - check if labels are empty
///    - update receive and change indexes
///    - parse psbt from backup
///    - import PSBTs
///    - import labels
pub async fn import_backup_at_launch(
    cache: Cache,
    wallet: Arc<Wallet>,
    config: Config,
    daemon: Arc<dyn Daemon + Sync + Send>,
    datadir: LianaDirectory,
    internal_bitcoind: Option<Bitcoind>,
    backup: Bip139Backup,
) -> Result<
    (
        Cache,
        Arc<Wallet>,
        Config,
        Arc<dyn Daemon + Sync + Send>,
        LianaDirectory,
        Option<Bitcoind>,
    ),
    RestoreBackupError,
> {
    // TODO: drop after support for restore to liana-connect
    if matches!(daemon.backend(), DaemonBackend::RemoteBackend) {
        return Err(RestoreBackupError::LianaConnectNotSupported);
    }

    // get backend info
    let info = daemon.get_info().await?;

    // check if networks matches
    let network = info.network;
    if Network::from(backup.network) != network {
        return Err(RestoreBackupError::Network);
    }

    // check if descriptors matches
    let descriptor = info.descriptors.main;
    let account = match backup.accounts.len() {
        0 => return Err(RestoreBackupError::NoAccount),
        1 => backup.accounts.first().expect("already checked"),
        _ => return Err(RestoreBackupError::SeveralAccounts),
    };

    let backup_descriptor = account
        .liana_descriptor()
        .ok_or(RestoreBackupError::InvalidDescriptor)?;

    if backup_descriptor != descriptor {
        return Err(RestoreBackupError::WrongDescriptor);
    }

    // check there is no labels in DB
    if account.labels.is_some()
        && !daemon
            .get_labels_bip329(0, u32::MAX)
            .await
            .map_err(|_| RestoreBackupError::GetLabels)?
            .to_vec()
            .is_empty()
    {
        return Err(RestoreBackupError::LabelsNotEmpty);
    }

    // parse PSBTs
    let mut psbts = Vec::new();
    for psbt_str in backup.psbts_of(account) {
        psbts.push(Psbt::from_str(psbt_str).map_err(|_| RestoreBackupError::InvalidPsbt)?);
    }

    // update receive & change index
    let db_receive = info.receive_index;
    let i = account.receive_index.unwrap_or(0);
    let receive = if db_receive < i { Some(i) } else { None };

    let db_change = info.change_index;
    let i = account.change_index.unwrap_or(0);
    let change = if db_change < i { Some(i) } else { None };

    daemon.update_deriv_indexes(receive, change).await?;

    // import labels
    if let Some(labels) = account.labels.clone().map(|l| l.into_vec()) {
        let labels: HashMap<LabelItem, Option<String>> = labels
            .into_iter()
            .filter_map(|l| {
                if let Some((item, label)) = LabelItem::from_bip329(&l, network) {
                    Some((item, Some(label)))
                } else {
                    None
                }
            })
            .collect();
        daemon.update_labels(&labels).await?;
    }

    // import PSBTs
    for psbt in psbts {
        if let Err(e) = daemon.update_spend_tx(&psbt).await {
            tracing::error!("Failed to restore PSBT: {e}")
        }
    }

    Ok((cache, wallet, config, daemon, datadir, internal_bitcoind))
}

pub async fn export_labels(
    sender: &UnboundedSender<Progress>,
    daemon: Option<Arc<dyn Daemon + Sync + Send>>,
    path: PathBuf,
) -> Result<(), Error> {
    let daemon = daemon.ok_or(Error::DaemonMissing)?;
    let mut labels = Labels::new(Vec::new());
    let mut offset = 0u32;
    loop {
        let mut fetched = daemon
            .get_labels_bip329(offset, DUMP_LABELS_LIMIT)
            .await?
            .into_vec();
        let fetch_len = fetched.len() as u32;
        labels.append(&mut fetched);
        if fetch_len < DUMP_LABELS_LIMIT {
            break;
        } else {
            offset += DUMP_LABELS_LIMIT;
        }
    }
    let json = labels.export()?;
    let mut file = open_file_write(&path).await?;

    file.write_all(json.as_bytes())?;
    send_progress!(sender, Progress(100.0));
    send_progress!(sender, Ended);
    Ok(())
}

pub async fn get_path(filename: String, write: bool) -> Option<PathBuf> {
    if write {
        rfd::AsyncFileDialog::new()
            .set_title("Choose a location to export...")
            .set_file_name(filename)
            .save_file()
            .await
            .map(|fh| fh.path().to_path_buf())
    } else {
        rfd::AsyncFileDialog::new()
            .set_title("Choose a file to import...")
            .set_file_name(filename)
            .pick_file()
            .await
            .map(|fh| fh.path().to_path_buf())
    }
}

fn warn_unrestored(warnings: &[String]) {
    for warning in warnings {
        log::warn!("{warning}");
    }
}

pub async fn app_backup(
    datadir: LianaDirectory,
    network: Network,
    wallet: Arc<Wallet>,
    daemon: Arc<dyn Daemon + Sync + Send>,
    sender: &UnboundedSender<Progress>,
) -> Result<String, backup::Error> {
    let backup = Bip139Backup::from_app(datadir, network, wallet, daemon, sender).await?;
    serde_json::to_string_pretty(&backup).map_err(|_| backup::Error::Json)
}

pub async fn app_backup_export(
    datadir: LianaDirectory,
    network: Network,
    wallet: Arc<Wallet>,
    encrypt: bool,
    daemon: Arc<dyn Daemon + Sync + Send>,
    path: PathBuf,
    sender: &UnboundedSender<Progress>,
) -> Result<(), Error> {
    let backup = app_backup(datadir.clone(), network, wallet.clone(), daemon, sender)
        .await
        .map_err(Error::Backup)?;
    if !encrypt {
        return export_string(sender, path, backup).await;
    }
    let bytes = encrypt_wallet_backup(
        &backup,
        &wallet.main_descriptor,
        !wallet.encrypted_backup_privacy_mode,
    )?;
    let mut file = open_file_write(&path).await?;
    file.write_all(&bytes)?;
    send_progress!(sender, Progress(100.0));
    send_progress!(sender, Ended);
    Ok(())
}

pub struct WalletBackupPayload<'a> {
    json: &'a str,
    descriptor: &'a LianaDescriptor,
}

impl ToPayload for WalletBackupPayload<'_> {
    fn to_payload(&self) -> Result<Vec<u8>, bip138::Error> {
        Ok(self.json.as_bytes().to_vec())
    }

    fn content_type(&self) -> Content {
        Content::Bip139
    }

    fn key_derivation_paths(&self) -> Result<Vec<(PublicKey, DerivationPath)>, bip138::Error> {
        self.descriptor.descriptor().key_derivation_paths()
    }

    fn keys(&self) -> Result<Vec<PublicKey>, bip138::Error> {
        self.descriptor.descriptor().keys()
    }

    fn warnings(&self) -> Result<Vec<Warning>, bip138::Error> {
        self.descriptor.descriptor().warnings()
    }

    fn exposed_keys(&self) -> Vec<[u8; 32]> {
        self.descriptor.descriptor().exposed_keys()
    }
}

pub fn encrypt_wallet_backup(
    json: &str,
    descriptor: &LianaDescriptor,
    store_common_paths: bool,
) -> Result<Vec<u8>, Error> {
    let bytes = EncryptedBackup::new()
        .set_payload(&WalletBackupPayload { json, descriptor })?
        .set_store_common_paths(store_common_paths)
        .encrypt()?
        .bytes;
    for key in descriptor.spendable_keys() {
        let key = dpk_to_root_pk(&key).map_err(|_| Error::EncryptionFailed)?;
        if decrypt_wallet_backup_with(&bytes, key).as_deref() != Some(json) {
            return Err(Error::EncryptionFailed);
        }
    }
    Ok(bytes)
}

fn decrypt_wallet_backup_with(bytes: &[u8], key: PublicKey) -> Option<String> {
    let decrypted = EncryptedBackup::new()
        .set_encrypted_payload(bytes)
        .ok()?
        .set_keys(vec![key])
        .decrypt()
        .ok()?;
    decrypted.into_iter().find_map(|item| match item {
        Decrypted::WalletBackup(bytes) => String::from_utf8(bytes).ok(),
        _ => None,
    })
}

pub fn decrypt_wallet_backup(bytes: &[u8], descriptor: &LianaDescriptor) -> Result<String, Error> {
    descriptor
        .spendable_keys()
        .iter()
        .filter_map(|key| dpk_to_root_pk(key).ok())
        .find_map(|key| decrypt_wallet_backup_with(bytes, key))
        .ok_or_else(|| {
            Error::BackupImport(
                "This encrypted file holds no wallet backup this wallet's keys can open".into(),
            )
        })
}

#[cfg(test)]
pub mod tests {
    use std::env;

    use bip138::{EncryptedMetadata, Version};
    use liana::miniscript::bitcoin::bip32::DerivationPath;

    use super::*;

    /// Descriptor encrypted in the backups of `test_assets/`.
    pub const ENCRYPTED_ASSETS_DESCRIPTOR: &str = "tr(tpubD6NzVbkrYhZ4XYBa9huubPUVRzmGGJoEjFF4i93okdJUBSiDenCbHMAZkjWYWiWoruNEgXouXEdKBL9gDWuxem4gwJMBEs3TVhhNw7AybcA/<0;1>/*,{and_v(v:multi_a(1,[bf3891f9/48'/1'/0'/2']tpubDF8FX2wbUi7rFS4xC8BfYDu6AScYFvRQBwouJeu2DzE55gJgQk2mSa56D9VbyU9YVdWNqWdFBqhWtV9ixZGbd83SRhr7EZUvGJ8QfYazwks/<2;3>/*,[08d94091/48'/1'/0'/2']tpubDEPcGiMo7Z9bwxKvqGU6Zwis2xoESJGKmbcX9Eu6puUgriny9UDCHCF1CpZyGT8s1Kj5diyT2kbe7tj1caWwVb2UYNF129rwNobcq4KTQbs/<2;3>/*),older(52596)),and_v(v:pk([bf3891f9/48'/1'/0'/2']tpubDF8FX2wbUi7rFS4xC8BfYDu6AScYFvRQBwouJeu2DzE55gJgQk2mSa56D9VbyU9YVdWNqWdFBqhWtV9ixZGbd83SRhr7EZUvGJ8QfYazwks/<0;1>/*),pk([08d94091/48'/1'/0'/2']tpubDEPcGiMo7Z9bwxKvqGU6Zwis2xoESJGKmbcX9Eu6puUgriny9UDCHCF1CpZyGT8s1Kj5diyT2kbe7tj1caWwVb2UYNF129rwNobcq4KTQbs/<0;1>/*))})#dn0kkwfc";

    pub fn test_asset_path(name: &str) -> PathBuf {
        env::current_dir().unwrap().join("test_assets").join(name)
    }

    pub fn test_asset(name: &str) -> Vec<u8> {
        fs::read(test_asset_path(name)).unwrap()
    }

    #[test]
    fn test_csv_label() {
        use liana::label::Label;
        assert_eq!(csv_label(&Label::None), "");
        assert_eq!(csv_label(&Label::Own("rent".into())), "\"rent\"");
        assert_eq!(csv_label(&Label::Payment("rent".into())), "\"rent\"");
        assert_eq!(
            csv_label(&Label::Own("a \"b\", c".into())),
            "\"a \"\"b\"\", c\""
        );
    }

    #[tokio::test]
    async fn test_import_descriptor_from_file() {
        let (sender, mut receiver) = unbounded_channel();
        let path = env::current_dir()
            .unwrap()
            .join("test_assets")
            .join("liana-jz5sm0xn.txt");
        println!("path: {}", path.display());
        import_descriptor(&sender, path, Network::Signet)
            .await
            .unwrap();
        let _msg = receiver.try_recv().unwrap();
        assert!(matches!(Progress::Progress(100.0), _msg));
        let raw_descriptor = "wsh(or_d(pk([8a550171/48'/1'/0'/2']tpubDFnCs5ZaCqopaNhgLCiXAwbkaBdcnuMt1VFoPsRpUrpidyvzG67MYjkfxw6HnTBhHqeU3xw2ioNBVcWY3jXwGhSyppEQvtn38GsL7RH1eef/<0;1>/*),and_v(v:pkh([8a550171/48'/1'/0'/2']tpubDFnCs5ZaCqopaNhgLCiXAwbkaBdcnuMt1VFoPsRpUrpidyvzG67MYjkfxw6HnTBhHqeU3xw2ioNBVcWY3jXwGhSyppEQvtn38GsL7RH1eef/<2;3>/*),older(52596))))#jz5sm0xn";
        let descr = LianaDescriptor::from_str(raw_descriptor).unwrap();
        let _msg = receiver.try_recv().unwrap();
        assert!(matches!(Progress::Descriptor(descr), _msg));
    }

    #[tokio::test]
    async fn test_import_descriptor_from_backup_file() {
        let (sender, mut receiver) = unbounded_channel();
        let path = env::current_dir()
            .unwrap()
            .join("test_assets")
            .join("liana-backup-2025-06-23T13-23-54.json");
        println!("path: {}", path.display());
        import_descriptor(&sender, path, Network::Signet)
            .await
            .unwrap();
        let _msg = receiver.try_recv().unwrap();
        assert!(matches!(Progress::Progress(100.0), _msg));
        let raw_descriptor = "wsh(or_d(pk([8a550171/48'/1'/0'/2']tpubDFnCs5ZaCqopaNhgLCiXAwbkaBdcnuMt1VFoPsRpUrpidyvzG67MYjkfxw6HnTBhHqeU3xw2ioNBVcWY3jXwGhSyppEQvtn38GsL7RH1eef/<0;1>/*),and_v(v:pkh([8a550171/48'/1'/0'/2']tpubDFnCs5ZaCqopaNhgLCiXAwbkaBdcnuMt1VFoPsRpUrpidyvzG67MYjkfxw6HnTBhHqeU3xw2ioNBVcWY3jXwGhSyppEQvtn38GsL7RH1eef/<2;3>/*),older(52596))))#jz5sm0xn";
        let descr = LianaDescriptor::from_str(raw_descriptor).unwrap();
        let _msg = receiver.try_recv().unwrap();
        assert!(matches!(Progress::Descriptor(descr), _msg));
    }

    const BACKUP_DESCRIPTOR: &str = "wsh(or_d(pk([8a550171/48'/1'/0'/2']tpubDFnCs5ZaCqopaNhgLCiXAwbkaBdcnuMt1VFoPsRpUrpidyvzG67MYjkfxw6HnTBhHqeU3xw2ioNBVcWY3jXwGhSyppEQvtn38GsL7RH1eef/<0;1>/*),and_v(v:pkh([8a550171/48'/1'/0'/2']tpubDFnCs5ZaCqopaNhgLCiXAwbkaBdcnuMt1VFoPsRpUrpidyvzG67MYjkfxw6HnTBhHqeU3xw2ioNBVcWY3jXwGhSyppEQvtn38GsL7RH1eef/<2;3>/*),older(52596))))#jz5sm0xn";

    /// Imports a test asset in an installer on `network`, returns the imported descriptor and
    /// backup network.
    async fn from_backup_asset(
        asset: &str,
        network: Network,
    ) -> Result<(String, Option<Network>), Error> {
        let (sender, mut receiver) = unbounded_channel();
        let path = env::current_dir().unwrap().join("test_assets").join(asset);
        from_backup(&sender, path, network).await?;
        match receiver.try_recv().unwrap() {
            Progress::WalletFromBackup((descriptor, network, _, _)) => {
                Ok((descriptor.to_string(), network))
            }
            msg => panic!("unexpected message: {:?}", msg),
        }
    }

    #[tokio::test]
    async fn test_from_backup_json_on_test_networks() {
        for network in [Network::Signet, Network::Testnet, Network::Regtest] {
            let imported = from_backup_asset("liana-backup-2025-06-23T13-23-54.json", network)
                .await
                .unwrap();
            assert_eq!(imported, (BACKUP_DESCRIPTOR.to_string(), None));
        }
    }

    #[tokio::test]
    async fn test_from_backup_descriptor() {
        for network in [Network::Signet, Network::Testnet, Network::Regtest] {
            let imported = from_backup_asset("liana-jz5sm0xn.txt", network)
                .await
                .unwrap();
            assert_eq!(imported, (BACKUP_DESCRIPTOR.to_string(), None));
        }
        let mainnet = from_backup_asset("liana-jz5sm0xn.txt", Network::Bitcoin).await;
        assert!(matches!(
            mainnet,
            Err(Error::BackupImport(msg)) if msg == "Descriptor is for wrong network"
        ));
    }

    #[test]
    fn test_parse_coldcard_xpub_json() {
        let path = env::current_dir()
            .unwrap()
            .join("test_assets")
            .join("coldcard-export.json");
        let mut file = File::open(path).unwrap();
        let mut raw = String::new();
        let _ = file.read_to_string(&mut raw).unwrap();
        let expected = "[c658b283/48'/1'/0'/2']tpubDFL5wzgPBYK5pZ2Kh1T8qrxnp43kjE5CXfguZHHBrZSWpkfASy5rVfj7prh11XdqkC1P3kRwUPBeX7AHN8XBNx8UwiprnFnEm5jyswiRD4p";
        assert_eq!(
            expected,
            parse_coldcard_xpub_json(&raw, Network::Signet)
                .unwrap()
                .unwrap()
                .to_string()
        );
    }

    #[test]
    fn test_parse_coldcard_xpub_json_network() {
        let testnet = "[c658b283/48'/1'/0'/2']tpubDFL5wzgPBYK5pZ2Kh1T8qrxnp43kjE5CXfguZHHBrZSWpkfASy5rVfj7prh11XdqkC1P3kRwUPBeX7AHN8XBNx8UwiprnFnEm5jyswiRD4p";
        let DescriptorPublicKey::XPub(mut key) = DescriptorPublicKey::from_str(testnet).unwrap()
        else {
            panic!("expected xpub");
        };
        key.xkey.network = Network::Bitcoin.into();
        let mainnet = DescriptorPublicKey::XPub(key).to_string();
        let mixed = serde_json::json!({"testnet": testnet, "mainnet": mainnet}).to_string();

        assert_eq!(
            parse_coldcard_xpub_json(&mixed, Network::Bitcoin)
                .unwrap()
                .unwrap()
                .to_string(),
            mainnet
        );
        for network in [Network::Signet, Network::Testnet, Network::Regtest] {
            assert_eq!(
                parse_coldcard_xpub_json(&mixed, network)
                    .unwrap()
                    .unwrap()
                    .to_string(),
                testnet
            );
            assert!(matches!(
                parse_coldcard_xpub_json(
                    &serde_json::json!({"mainnet": mainnet}).to_string(),
                    network
                ),
                Err(Error::XpubNetwork)
            ));
        }
        assert!(matches!(
            parse_coldcard_xpub_json(
                &serde_json::json!({"testnet": testnet}).to_string(),
                Network::Bitcoin
            ),
            Err(Error::XpubNetwork)
        ));
    }

    const COLDCARD_BIP48_XPUBS: &[&str] = &[
        "tpubDFL5wzgPBYK5n8PcF6eeP6QiRU36Sv5F7cEUkQjYtYKp5GneaL7LApc4RgtwKzq3HRoqG2nBto8KTkqWXA4a5NjuJjfXKF4WEafVFDoCv6D",
        "tpubDFL5wzgPBYK5pZ2Kh1T8qrxnp43kjE5CXfguZHHBrZSWpkfASy5rVfj7prh11XdqkC1P3kRwUPBeX7AHN8XBNx8UwiprnFnEm5jyswiRD4p",
        "tpubDFL5wzgPBYK5s16QPwj7FdPisAs327NZLzhsdzmMhY9fTSUnKJmDTti4r9Tt6v53MC9gLFNd5VCyaH6osGVa16xx5aPhXrvYKmuDiA9ZHEY",
        "tpubD9igfknqdxws6NcGskHWQKpn9WAUne9cjCqKSqUiooFE7q3NeF6r6txuanvztmQVytnz1nZWs9GD4oqRdCTn3fA5n1rFTAEEhT3wdGVinE4",
    ];

    const COLDCARD_JSON_ONLY_XPUBS: &[&str] = &[
        "tpubD6NzVbkrYhZ4XHQ1pLJ7pdpEGWCVbSUEaUakxnrtENzaZaDp4vL6gBgGH7n983ZPgsVe5G2JEAM2oYZkEPCNrfo9XLq8nHFhp9GzFjGc1uQ",
        "tpubDCrmGPwVjNJsLneNJ8B4khqynGfxRGJ8em58RXnaRCTJfW4BboGjfsiNTJ5whZVz2dfHX1iHjRgKgNwna9XcwM3wKrEHHcUP1QupMiwyS2F",
        "tpubDDMPh7VRRQ7wTqXUX3gaoaJjnDQk7S4XNkK1WWsJPAVcfHMWRLtuazb5FXq86koy1C1EJuL9LDormd9etx8A7i2NX2qKQfPXhKS3Ks6mpNY",
        "tpubDDKQtgKtTeTVWPwRDTTvCf3XhMXo1oD721JrR6jyk9HpBQd38BpA9hWyV7zAF5xbPXhzu5eMrfKGzR2Y5EKagatyGgPLh1uPzJDhYaBqHTH",
        "tpubDDNzAa2tRWaaZ3FEMssb8c3B5rKJ1mNoYoVMqDJDDG15GTY19qUPerQ8pC9M4fJxtv6GGQ7ygkaLCZsiWk727u6YqGVJmiBdLBzrciq4kag",
    ];

    fn xpubs(list: &[&str]) -> BTreeSet<Xpub> {
        list.iter().map(|s| Xpub::from_str(s).unwrap()).collect()
    }

    fn coldcard_xpubs() -> BTreeSet<Xpub> {
        xpubs(&[COLDCARD_BIP48_XPUBS, COLDCARD_JSON_ONLY_XPUBS].concat())
    }

    fn json_xpubs(test_asset: &str) -> BTreeSet<Xpub> {
        let path = env::current_dir()
            .unwrap()
            .join("test_assets")
            .join(test_asset);
        parse_json_xpubs(&fs::read_to_string(path).unwrap())
            .into_iter()
            .map(|key| key.xkey)
            .collect()
    }

    #[test]
    fn test_parse_json_xpubs() {
        assert_eq!(json_xpubs("coldcard-export.json"), coldcard_xpubs());
        assert_eq!(
            json_xpubs("ccxp-C658B283.json"),
            xpubs(COLDCARD_BIP48_XPUBS)
        );
        assert!(parse_json_xpubs("not a json").is_empty());
    }

    #[tokio::test]
    async fn test_import_bare_xpubs() {
        let path = env::current_dir()
            .unwrap()
            .join("test_assets")
            .join("coldcard-export.json");

        let (sender, mut receiver) = unbounded_channel();
        import_bare_xpubs(&sender, path.clone(), Network::Signet)
            .await
            .unwrap();
        assert!(matches!(
            receiver.try_recv().unwrap(),
            Progress::Progress(p) if p == 100.0
        ));
        let expected: Vec<_> = coldcard_xpubs().into_iter().collect();
        assert!(matches!(
            receiver.try_recv().unwrap(),
            Progress::Xpubs(x) if x == expected
        ));

        let (sender, _receiver) = unbounded_channel();
        assert!(matches!(
            import_bare_xpubs(&sender, path, Network::Bitcoin).await,
            Err(Error::XpubNetwork)
        ));
    }

    #[test]
    fn test_parse_coldcard_xpub_ccxp() {
        let path = env::current_dir()
            .unwrap()
            .join("test_assets")
            .join("ccxp-C658B283.json");
        let mut file = File::open(path).unwrap();
        let mut raw = String::new();
        let _ = file.read_to_string(&mut raw).unwrap();
        let expected = "[c658b283/48'/1'/0'/2']tpubDFL5wzgPBYK5pZ2Kh1T8qrxnp43kjE5CXfguZHHBrZSWpkfASy5rVfj7prh11XdqkC1P3kRwUPBeX7AHN8XBNx8UwiprnFnEm5jyswiRD4p";
        assert_eq!(
            expected,
            parse_coldcard_xpub_ccxp(&raw).unwrap().to_string()
        );
    }

    fn assert_only_spendable_keys_decrypt(bytes: &[u8], descriptor: &LianaDescriptor) {
        let backup = EncryptedBackup::new().set_encrypted_payload(bytes).unwrap();
        for key in descriptor.spendable_keys() {
            let decrypted = backup
                .clone()
                .set_keys(vec![dpk_to_root_pk(&key).unwrap()])
                .decrypt()
                .unwrap();
            match decrypted.as_slice() {
                [Decrypted::Descriptor(d)] => assert_eq!(d.to_string(), descriptor.to_string()),
                other => panic!("not a single descriptor: {:?}", other),
            }
        }
        let mut other_keys = vec![bip341_nums()];
        if let Some(unspendable) = descriptor.process_unspendable_key() {
            other_keys.push(dpk_to_root_pk(&unspendable).unwrap());
        }
        for key in other_keys {
            assert_eq!(
                backup.clone().set_keys(vec![key]).decrypt(),
                Err(bip138::Error::WrongKey)
            );
        }
    }

    fn assert_decrypts_assets_descriptor(bytes: &[u8]) {
        let descriptor = LianaDescriptor::from_str(ENCRYPTED_ASSETS_DESCRIPTOR).unwrap();
        assert_eq!(descriptor.spendable_keys().len(), 2);
        assert!(descriptor.process_unspendable_key().is_some());
        assert_only_spendable_keys_decrypt(bytes, &descriptor);
    }

    #[test]
    fn test_import_encrypted_descriptor_v0() {
        let bytes = test_asset("v0.bed");
        assert!(bytes.starts_with(b"BEB"));

        let metadata = EncryptedMetadata::from_encrypted_payload(&bytes).unwrap();
        assert_eq!(metadata.version, Version::V0);
        assert_eq!(
            metadata.derivation_paths,
            vec![DerivationPath::from_str("m/48'/1'/0'/2'").unwrap()]
        );

        assert_decrypts_assets_descriptor(&bytes);
    }

    #[test]
    fn test_import_encrypted_descriptor_v1() {
        let bytes = test_asset("v1.bip138");
        assert!(bytes.starts_with(b"BIP138"));

        let metadata = EncryptedMetadata::from_encrypted_payload(&bytes).unwrap();
        assert_eq!(metadata.version, Version::V1);
        assert!(metadata.derivation_paths.is_empty());

        assert_decrypts_assets_descriptor(&bytes);
    }

    #[test]
    fn test_import_encrypted_descriptor_v1_base64() {
        let text = test_asset("v1.txt");
        assert!(text.starts_with(b"QklQMTM4"));
        assert_decrypts_assets_descriptor(&text);
    }

    #[tokio::test]
    async fn test_export_encrypted_descriptor() {
        let descriptors = [
            // single key with a timelocked recovery key
            "wsh(or_d(pk([8a550171/48'/1'/0'/2']tpubDFnCs5ZaCqopaNhgLCiXAwbkaBdcnuMt1VFoPsRpUrpidyvzG67MYjkfxw6HnTBhHqeU3xw2ioNBVcWY3jXwGhSyppEQvtn38GsL7RH1eef/<0;1>/*),and_v(v:pkh([8a550171/48'/1'/0'/2']tpubDFnCs5ZaCqopaNhgLCiXAwbkaBdcnuMt1VFoPsRpUrpidyvzG67MYjkfxw6HnTBhHqeU3xw2ioNBVcWY3jXwGhSyppEQvtn38GsL7RH1eef/<2;3>/*),older(52596))))#jz5sm0xn",
            // multisig with two recovery paths
            "wsh(or_i(and_v(v:thresh(3,pkh([636adf3f/48'/1'/0'/2']tpubDEE9FvWbG4kg4gxDNrALgrWLiHwNMXNs8hk6nXNPw4VHKot16xd2251vwi2M6nsyQTkak5FJNHVHkCcuzmvpSbWHdumX3DxpDm89iTfSBaL/<4;5>/*),a:pkh([172ba1bc/48'/1'/0'/2']tpubDEgTZEAraUrKmnbyKJuXYGFPzNCm82bjMqd2GRy2HKviJ1moLtEZrHoUeG2o6uyWLEGx4yBWpctAmxcBx1b5nrrrBo5LjskRxRMDmwkuKxq/<4;5>/*),a:pkh([903115ef/48'/1'/0'/2']tpubDF2Hqd3HXUn5bDMVa2gssqmdTjQsLm9Vc8CSSJFk4YwQg8PChCZiWopAeQ6ZCEWt21n1W8ApEGxEvtB8uPnWW6EG3fwPAFnFM8US4QmgKvp/<4;5>/*)),older(6)),or_d(multi(3,[636adf3f/48'/1'/0'/2']tpubDEE9FvWbG4kg4gxDNrALgrWLiHwNMXNs8hk6nXNPw4VHKot16xd2251vwi2M6nsyQTkak5FJNHVHkCcuzmvpSbWHdumX3DxpDm89iTfSBaL/<0;1>/*,[172ba1bc/48'/1'/0'/2']tpubDEgTZEAraUrKmnbyKJuXYGFPzNCm82bjMqd2GRy2HKviJ1moLtEZrHoUeG2o6uyWLEGx4yBWpctAmxcBx1b5nrrrBo5LjskRxRMDmwkuKxq/<0;1>/*,[903115ef/48'/1'/0'/2']tpubDF2Hqd3HXUn5bDMVa2gssqmdTjQsLm9Vc8CSSJFk4YwQg8PChCZiWopAeQ6ZCEWt21n1W8ApEGxEvtB8uPnWW6EG3fwPAFnFM8US4QmgKvp/<0;1>/*),and_v(v:thresh(2,pkh([636adf3f/48'/1'/0'/2']tpubDEE9FvWbG4kg4gxDNrALgrWLiHwNMXNs8hk6nXNPw4VHKot16xd2251vwi2M6nsyQTkak5FJNHVHkCcuzmvpSbWHdumX3DxpDm89iTfSBaL/<2;3>/*),a:pkh([172ba1bc/48'/1'/0'/2']tpubDEgTZEAraUrKmnbyKJuXYGFPzNCm82bjMqd2GRy2HKviJ1moLtEZrHoUeG2o6uyWLEGx4yBWpctAmxcBx1b5nrrrBo5LjskRxRMDmwkuKxq/<2;3>/*),a:pkh([903115ef/48'/1'/0'/2']tpubDF2Hqd3HXUn5bDMVa2gssqmdTjQsLm9Vc8CSSJFk4YwQg8PChCZiWopAeQ6ZCEWt21n1W8ApEGxEvtB8uPnWW6EG3fwPAFnFM8US4QmgKvp/<2;3>/*)),older(3)))))#jxya9h7u",
            // taproot with an unspendable internal key
            ENCRYPTED_ASSETS_DESCRIPTOR,
        ];
        let dir = env::temp_dir().join(format!("liana-export-encrypted-{}", std::process::id()));
        for (i, descr_str) in descriptors.iter().enumerate() {
            let descriptor = LianaDescriptor::from_str(descr_str).unwrap();
            for store_common_paths in [true, false] {
                let path = dir.join(format!("{i}-{store_common_paths}.bip138"));
                let (sender, mut receiver) = unbounded_channel();
                export_encrypted_descriptor(
                    &sender,
                    path.clone(),
                    descriptor.clone(),
                    store_common_paths,
                )
                .await
                .unwrap();
                assert!(matches!(receiver.try_recv(), Ok(Progress::Progress(p)) if p == 30.0));
                assert!(matches!(receiver.try_recv(), Ok(Progress::Progress(p)) if p == 100.0));
                assert!(matches!(receiver.try_recv(), Ok(Progress::Ended)));

                let bytes = fs::read(&path).unwrap();
                assert!(bytes.starts_with(b"BIP138"));
                let metadata = EncryptedMetadata::from_encrypted_payload(&bytes).unwrap();
                assert_eq!(metadata.version, Version::V1);
                // m/48'/1'/0'/2' is a common path of the BIP, stored only on request
                if store_common_paths {
                    assert_eq!(
                        metadata.derivation_paths,
                        vec![DerivationPath::from_str("m/48'/1'/0'/2'").unwrap()]
                    );
                } else {
                    assert!(metadata.derivation_paths.is_empty());
                }

                assert_only_spendable_keys_decrypt(&bytes, &descriptor);
            }
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn test_from_backup_detects_encrypted_file() {
        for name in ["v0.bed", "v1.bip138", "v1.txt"] {
            let (sender, mut receiver) = unbounded_channel();
            from_backup(&sender, test_asset_path(name), Network::Signet)
                .await
                .unwrap();
            match receiver.try_recv() {
                Ok(Progress::EncryptedFile(bytes)) => assert_eq!(bytes, test_asset(name)),
                other => panic!("{} not detected as encrypted: {:?}", name, other),
            }
        }
    }

    #[tokio::test]
    async fn test_import_descriptor_detects_encrypted_file() {
        for name in [
            "v0.bed",    /*v0*/
            "v1.bip138", /*v1 binary*/
            "v1.txt",    /*v1 base64*/
        ] {
            let (sender, mut receiver) = unbounded_channel();
            import_descriptor(&sender, test_asset_path(name), Network::Signet)
                .await
                .unwrap();
            match receiver.try_recv() {
                Ok(Progress::EncryptedFile(bytes)) => assert_eq!(bytes, test_asset(name)),
                other => panic!("{} not detected as encrypted: {:?}", name, other),
            }
        }
    }

    #[test]
    fn test_plaintext_backup_not_detected_as_encrypted() {
        for name in [
            "liana-jz5sm0xn.txt",
            "liana-backup-2025-06-23T13-23-54.json",
        ] {
            assert!(EncryptedBackup::new()
                .set_encrypted_payload(&test_asset(name))
                .is_err());
        }
    }

    fn wallet_backup() -> String {
        String::from_utf8(test_asset("backup/liana.bip139")).unwrap()
    }

    fn wallet_descriptor() -> LianaDescriptor {
        let descriptor = test_asset("backup/wallet.descriptor");
        LianaDescriptor::from_str(String::from_utf8(descriptor).unwrap().trim()).unwrap()
    }

    #[test]
    fn an_encrypted_wallet_backup_opens_with_each_key_of_the_descriptor() {
        let json = wallet_backup();
        let descriptor = wallet_descriptor();
        let bytes = encrypt_wallet_backup(&json, &descriptor, true).unwrap();
        for key in descriptor.spendable_keys() {
            let key = dpk_to_root_pk(&key).unwrap();
            assert_eq!(
                decrypt_wallet_backup_with(&bytes, key).as_deref(),
                Some(json.as_str())
            );
        }
        let decrypted = decrypt_wallet_backup(&bytes, &descriptor).unwrap();
        let (backup, _) = backup::read(&decrypted).unwrap();
        assert_eq!(backup.accounts[0].liana_descriptor(), Some(descriptor));
    }

    #[test]
    fn a_wallet_backup_encrypted_to_other_keys_is_refused() {
        let bytes = encrypt_wallet_backup(&wallet_backup(), &wallet_descriptor(), true).unwrap();
        let other = LianaDescriptor::from_str(ENCRYPTED_ASSETS_DESCRIPTOR).unwrap();
        assert!(decrypt_wallet_backup(&bytes, &other).is_err());
    }
}
