{
  description = "SvelteKit development shell";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { nixpkgs, ... }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "x86_64-darwin"
        "aarch64-darwin"
      ];
      forAllSystems = nixpkgs.lib.genAttrs systems;
    in
    {
      devShells = forAllSystems (
        system:
        let
          pkgs = import nixpkgs {
            inherit system;
            # config.allowUnsupportedSystem = true;
          };
        in
        {
          default = pkgs.mkShell {
            buildInputs = with pkgs; [
              rustup

              # Rust libs
              pkg-config
              alsa-lib
              cmake
              pkgsCross.mingwW64.buildPackages.gcc
            ];

            packages = with pkgs; [
              (vscode-with-extensions.override {
                vscode = vscodium;
                vscodeExtensions =
                  with vscode-extensions;
                  [
                    dbaeumer.vscode-eslint
                    prettier.prettier-vscode
                    svelte.svelte-vscode
                    rust-lang.rust-analyzer
                  ]
                  ++ pkgs.vscode-utils.extensionsFromVscodeMarketplace [
                    {
                      name = "vscode-teal";
                      publisher = "pdesaulniers";
                      version = "0.11.0";
                      sha256 = "sha256-idIXnJ5NedwYwuEBPjKc7+UWztodpFboSSfp+oFFNic=";
                    }
                  ];
              })
            ];

            shellHook = ''
              export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc
              export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS="-L native=${pkgs.pkgsCross.mingwW64.windows.pthreads}/lib"

              export CC_x86_64_pc_windows_gnu=x86_64-w64-mingw32-gcc
              export CXX_x86_64_pc_windows_gnu=x86_64-w64-mingw32-g++
              export AR_x86_64_pc_windows_gnu=x86_64-w64-mingw32-ar
            '';
          };
        }
      );
    };
}
