{
  description = "Dev shell to help contributing to liana";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";
    crane.url = "github:ipetkov/crane";
    fenix = {
      url = "github:nix-community/fenix";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    lipo = {
      url = "github:edouardparis/lipo-flake";
      inputs.nixpkgs.follows = "nixpkgs";
      inputs.flake-utils.follows = "flake-utils";
    };
  };

  outputs = { self, nixpkgs, flake-utils, crane, fenix, lipo, ... }:
    flake-utils.lib.eachDefaultSystem (system:
      let
        pkgs = import nixpkgs { inherit system; config = { allowUnfree = true; };};

        inherit (pkgs) lib;

        toolchain = fenix.packages.${system}.fromToolchainFile {
          file = ./rust-toolchain.toml;
          sha256 = "sha256-SJwZ8g0zF2WrKDVmHrVG3pD2RGoQeo24MEXnNx5FyuI=";
        };

        craneLib = (crane.mkLib pkgs).overrideToolchain toolchain;

        # mrustc-bootstrapped rustc, used for every release build. fenix is kept
        # for the dev shells only.
        bootstrap = import ./nix/bootstrap {
          inherit pkgs lib;
        };

        craneLibBootstrap = (crane.mkLib pkgs).overrideToolchain bootstrap.toolchain;
        craneLibBootstrapApple = (crane.mkLib pkgs).overrideToolchain bootstrap.toolchainApple;

        lianaPackages = import ./nix/liana.nix {
          inherit craneLib craneLibBootstrap craneLibBootstrapApple pkgs lib;
          lipo = lipo.packages.${system}.lipo;
          rootPath = ./.;
        };

        lianaBusinessPackages = import ./nix/liana-business.nix {
          inherit craneLib craneLibBootstrap craneLibBootstrapApple pkgs lib;
          lipo = lipo.packages.${system}.lipo;
          rootPath = ./.;
        };

        # Common build inputs for all shells
        commonBuildInputs = with pkgs; [
          expat
          clang
          libclang
          fontconfig
          freetype
          freetype.dev
          libGL
          pkg-config
          udev
          wayland
          libxkbcommon
          libx11
          libxcursor
          libxi
          libxrandr
        ];

        # Minimal shell without Rust toolchain
        minimalShell = pkgs.mkShell rec {
          # `bindgenHook` exports LIBCLANG_PATH and BINDGEN_EXTRA_CLANG_ARGS, needed by the
          # `bindgen` build scripts of some dependencies (for instance `v4l2-sys-mit`).
          nativeBuildInputs = [ pkgs.rustPlatform.bindgenHook ];
          buildInputs = commonBuildInputs;

          LD_LIBRARY_PATH =
            builtins.foldl' (a: b: "${a}:${b}/lib") "${pkgs.vulkan-loader}/lib" buildInputs;
        };

        # Full development shell with Rust toolchain
        devShell = pkgs.mkShell rec {
          nativeBuildInputs = [ pkgs.rustPlatform.bindgenHook ];
          buildInputs = commonBuildInputs ++ [ toolchain ];

          LD_LIBRARY_PATH =
            builtins.foldl' (a: b: "${a}:${b}/lib") "${pkgs.vulkan-loader}/lib" buildInputs;
        };

        libdmg-hfsplus = pkgs.callPackage ./nix/libdmg-hfsplus.nix { };

        # PKCS#11 module for the Certum card holding the Windows code signing key (contrib/release/sign.sh)
        certumPkcs11 = pkgs.callPackage ./nix/certum-pkcs11.nix { };

        releaseShell = pkgs.mkShell {
          # Trust bundle for `osslsigncode verify` (contrib/release/sign.sh)
          LIANA_CA_BUNDLE = "${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt";
          buildInputs = [
            pkgs.unzip
            pkgs.gnutar
            pkgs.dpkg
            pkgs.rcodesign
            # Windows installer Authenticode signing (contrib/release/sign.sh, contrib/release/windows/)
            pkgs.osslsigncode
            pkgs.pkcs11-provider
            pkgs.opensc
            pkgs.openssl
            pkgs.curl
            pkgs._7zz
            # macOS .dmg creation (contrib/release/macos/create-dmg.sh)
            pkgs.xorriso
            libdmg-hfsplus
            (pkgs.python3.withPackages (ps: [ ps.ds-store ]))
          ] ++ [ toolchain ];

          # Where `osslsigncode -provider pkcs11` finds the pkcs11-provider module.
          OPENSSL_MODULES = "${pkgs.pkcs11-provider}/lib/ossl-modules";
        };

      in {
        packages = {
          liana = lianaPackages;
          liana-business = lianaBusinessPackages;
        } // pkgs.lib.optionalAttrs (system == "x86_64-linux") {
          certum-pkcs11 = certumPkcs11;
          inherit (bootstrap) mrustc mrustc-minicargo rustc-bootstrap-stage1-build rustc-bootstrap-stage1 rustc-bootstrap darwin-std toolchainApple;
        };

        devShells = {
          minimal = minimalShell;
          release = releaseShell;
          default = devShell;
        };
      }
    );
}
