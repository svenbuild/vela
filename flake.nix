{
  description = "Vela file manager";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";

  outputs =
    { self, nixpkgs }:
    let
      inherit (nixpkgs.lib) fileset;
      source = fileset.toSource {
        root = ./.;
        fileset = fileset.unions [
          ./CHANGELOG.md
          ./LICENSE.md
          ./env.d.ts
          ./eslint.config.ts
          ./index.html
          ./package.json
          ./package-lock.json
          (fileset.difference ./packaging/linux ./packaging/linux/README.md)
          ./public
          ./scripts
          ./src
          ./src-shared
          ./src-tauri
          ./tsconfig.app.json
          ./tsconfig.json
          ./tsconfig.node.json
          ./tsconfig.vitest.json
          ./vite.config.ts
          ./vitest.config.ts
        ];
      };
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
            inherit source;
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
