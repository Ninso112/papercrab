# Packages for package managers

The release workflow builds and attaches these on its own:

| Package | File on the release | Install |
| --- | --- | --- |
| Debian, Ubuntu | `papercrab_<version>_amd64.deb` | `sudo apt install ./papercrab_<version>_amd64.deb` |
| Arch Linux | `papercrab-<version>-1-x86_64.pkg.tar.zst` | `sudo pacman -U ./papercrab-<version>-1-x86_64.pkg.tar.zst` |

Copies installed from a package don't update themselves (the package manager owns the files): Papercrab says when a new version is out and links to it.

The repositories below need a submission from an account of yours. `generate.sh` writes the files for a published release, with the checksums GitHub reports for it:

```sh
bash packaging/generate.sh 0.2.0     # writes packaging/out/
```

## Arch User Repository (`papercrab-bin`)

Needs an [AUR account](https://aur.archlinux.org/register) with your SSH key.

```sh
git clone ssh://aur@aur.archlinux.org/papercrab-bin.git
cp packaging/out/aur/PKGBUILD papercrab-bin/
cd papercrab-bin
makepkg --printsrcinfo > .SRCINFO
makepkg -si                      # try it once
git add PKGBUILD .SRCINFO
git commit -m "papercrab-bin <version>"
git push
```

Then `yay -S papercrab-bin` works. Repeat for each release.

## winget (`Ninso112.Papercrab`)

Needs a fork of [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs).

1. Copy `packaging/out/winget/manifests/` over the fork's `manifests/` folder (it adds `manifests/n/Ninso112/Papercrab/<version>/`).
2. On Windows, check it: `winget validate --manifest manifests\n\Ninso112\Papercrab\<version>` and `winget install --manifest …`.
3. Open a pull request against microsoft/winget-pkgs. Their checks run the installer; a maintainer merges it.

Then `winget install Ninso112.Papercrab` works. For later versions, [wingetcreate](https://github.com/microsoft/winget-create) can open the pull request: `wingetcreate update Ninso112.Papercrab -u <installer url> -v <version> --submit`.

## Homebrew (cask)

The simplest home is a tap of your own: a repository named `homebrew-tap` on your account.

```sh
mkdir -p Casks && cp packaging/out/homebrew/papercrab.rb Casks/
git add Casks/papercrab.rb && git commit -m "papercrab <version>" && git push
```

Then `brew install --cask ninso112/tap/papercrab` works. The main `homebrew/cask` repository only takes apps that are notarized and widely used, so the tap is the way for now.

## Not here

- **Flatpak:** the sandbox keeps the app from the scanner tools on the system (`scanimage`, `ocrmypdf`), so it would have to bundle SANE and its backends.
