{
  description = "Vela file manager";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";

  outputs =
    { self, nixpkgs }:
    let
      forLinux = nixpkgs.lib.genAttrs [
        "x86_64-linux"
        "aarch64-linux"
      ];
    in
    {
      packages = forLinux (
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
        in
        {
          default = pkgs.callPackage ./package.nix {
            source = self.outPath;
            sourceVersion = (builtins.fromJSON (builtins.readFile ./package.json)).version;
            cargoLock.lockFile = ./src-tauri/Cargo.lock;
          };
        }
      );

      apps = forLinux (system: {
        default = {
          type = "app";
          program = "${self.packages.${system}.default}/bin/vela";
          meta.description = "Vela file manager";
        };
      });

      devShells = forLinux (system: {
        default = import ./shell.nix { pkgs = nixpkgs.legacyPackages.${system}; };
      });
    };
}
