let
  nixpkgs = builtins.fetchTarball {
    url = "https://github.com/nixos/nixpkgs/archive/6598329e7da0d7d33657be20d261893218fb2cae.tar.gz";
    sha256 = "sha256:081da6vawa7j56lfi2gp6mqjk1mmc0f6ay3cx33685r29hw7qzjm";
    name = "source";
  };

  pkgs = import nixpkgs {
    config = {};
    overlays = [
      (self: super: {
        yosys = super.yosys.overrideAttrs (old: {
          patches = (old.patches or []) ++ [
            (super.fetchurl {
              url = "https://github.com/taktoa/yosys/commit/dff1a73b19e9fdfb94370c624a48ca624d515b23.patch";
              sha256 = "sha256-ZG0lQG0hGGZEjE1uyyG0434WuyZB7vPw5XPf1wSD8J4=";
            })
          ];

          doCheck = false;
        });
      })
    ];
  };
in

pkgs.callPackage (

  { rustPlatform, lib, yosys, iverilog }:

  rustPlatform.buildRustPackage {
    pname = "udp-fuzzer";
    version = "0.1.0";

    src = lib.cleanSourceWith {
      src = ./.;
      filter = name: type:
        baseNameOf (toString name) != "target" && lib.cleanSourceFilter name type;
    };

    cargoLock = {
      lockFile = ./Cargo.lock;
    };

    nativeBuildInputs = [ yosys iverilog ];
  }

) {}
