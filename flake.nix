{
  description = "scop2flop: count the floating-point operations of SCoPs in C code";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    systems.url = "github:nix-systems/default";
    flake-utils = {
      url = "github:numtide/flake-utils";
      inputs.systems.follows = "systems";
    };
  };

  outputs =
    {
      self,
      nixpkgs,
      flake-utils,
      ...
    }:
    flake-utils.lib.eachDefaultSystem (
      system:
      let
        pkgs = import nixpkgs { inherit system; };
        inherit (pkgs) lib stdenv;

        # pet (bundled with barvinok) is built against this LLVM/clang.
        llvm = pkgs.llvmPackages_19;

        osl = stdenv.mkDerivation {
          pname = "openscop";
          version = "0.9.7";
          src = pkgs.fetchFromGitHub {
            owner = "periscop";
            repo = "openscop";
            rev = "0.9.7";
            hash = "sha256-GUbbxnspwKzejcgESS1ma7PIVFZcWeKcD74is5G4yGU=";
          };
          nativeBuildInputs = [ pkgs.autoreconfHook ];
          buildInputs = [ pkgs.gmp ];
          enableParallelBuilding = true;
        };

        clan = stdenv.mkDerivation {
          pname = "clan";
          version = "0.8.1";
          src = pkgs.fetchFromGitHub {
            owner = "periscop";
            repo = "clan";
            rev = "0.8.1";
            hash = "sha256-S4IDLvsAiXjn2BYBdnr0XbggwtKf7AQ2lFTiMYz0Klk=";
          };
          nativeBuildInputs = [
            pkgs.autoreconfHook
            pkgs.bison
            pkgs.flex
          ];
          buildInputs = [ osl ];
          configureFlags = [
            "--with-osl=system"
            "--with-osl-prefix=${osl}"
          ];
          enableParallelBuilding = true;
        };

        # pet runs the clang driver in-process from CLANG_PREFIX, which its
        # configure takes from `llvm-config --prefix`. Provide one prefix that
        # holds the clang binary, its resource directory, headers and libraries.
        clangPrefix = pkgs.symlinkJoin {
          name = "clang-prefix-${llvm.llvm.version}";
          paths = [
            llvm.clang
            llvm.libclang.lib
            llvm.libclang.dev
            llvm.llvm.lib
            llvm.llvm.dev
          ];
          postBuild = ''
            rm -f $out/bin/llvm-config
            cat > $out/bin/llvm-config <<EOF
            #!${pkgs.runtimeShell}
            if [ "\$1" = --prefix ]; then echo $out; exit 0; fi
            exec ${llvm.llvm.dev}/bin/llvm-config "\$@"
            EOF
            chmod +x $out/bin/llvm-config
          '';
        };

        mkBarvinok =
          { withPet }:
          stdenv.mkDerivation rec {
            pname = "barvinok";
            version = "0.41.8";
            src = pkgs.fetchurl {
              url = "https://barvinok.sourceforge.io/barvinok-${version}.tar.gz";
              hash = "sha256-zED+7lqILqn7ruaWswPzd+nEayMhgxMDSAvtGtuOyjo=";
            };
            nativeBuildInputs = [ pkgs.pkg-config ];
            buildInputs = [
              pkgs.gmp
              pkgs.ntl
            ]
            ++ lib.optionals withPet [
              llvm.llvm
              llvm.libclang
              pkgs.libyaml
            ];
            configureFlags = [
              "--disable-shared-barvinok"
              "--with-isl=bundled"
              "--with-polylib=bundled"
            ]
            ++ (
              if withPet then
                [
                  "--with-pet=bundled"
                  "--with-clang-prefix=${clangPrefix}"
                ]
              else
                [ "--with-pet=no" ]
            );
            env = lib.optionalAttrs withPet {
              NIX_CFLAGS_COMPILE = "-I${clangPrefix}/include";
              NIX_LDFLAGS = "-L${clangPrefix}/lib";
              # isl's interface generator and pet run clang in-process, bypassing
              # the cc-wrapper; the clang driver still honours CPATH.
              CPATH = "${lib.getDev stdenv.cc.libc}/include";
            };
            enableParallelBuilding = true;
          };

        barvinok = mkBarvinok { withPet = true; };
        barvinok-no-pet = mkBarvinok { withPet = false; };

        mkScop2flop =
          { barvinok, withPet }:
          pkgs.rustPlatform.buildRustPackage {
            pname = "scop2flop";
            version = "0.2.0";
            src = lib.cleanSource ./.;
            cargoLock.lockFile = ./Cargo.lock;
            nativeBuildInputs = [
              pkgs.pkg-config
              pkgs.rustPlatform.bindgenHook
            ];
            buildInputs = [
              pkgs.gmp
              pkgs.ntl
              osl
              clan
              barvinok
            ]
            ++ lib.optionals withPet [
              llvm.llvm
              llvm.libclang
              pkgs.libyaml
            ];
            env = {
              SCOP2FLOP_FETCH_DEPS = "0";
              SCOP2FLOP_WITH_PET = if withPet then "on" else "off";
            };
            doCheck = true;
            meta = {
              description = "Count the floating-point operations of SCoPs in C code";
              license = lib.licenses.gpl3Plus;
              mainProgram = "scop2flop";
            };
          };

        scop2flop = mkScop2flop {
          inherit barvinok;
          withPet = true;
        };
        scop2flop-no-pet = mkScop2flop {
          barvinok = barvinok-no-pet;
          withPet = false;
        };
      in
      {
        packages = {
          default = scop2flop;
          no-pet = scop2flop-no-pet;
          inherit
            osl
            clan
            barvinok
            barvinok-no-pet
            ;
        };

        apps.default = flake-utils.lib.mkApp { drv = scop2flop; };

        checks = {
          default = scop2flop;
          no-pet = scop2flop-no-pet;
        };

        devShells.default = pkgs.mkShell {
          inputsFrom = [ scop2flop ];
          packages = [
            pkgs.clippy
            pkgs.rustfmt
            pkgs.rust-analyzer
            pkgs.gdb
          ];
        };
      }
    );
}
