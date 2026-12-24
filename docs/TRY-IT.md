# Try Edel OS

**This is a preview, for testing only.** It makes no promise yet. The one image is a text console with updates, rollback, the settings file and the installer on a machine with no screen; with a screen it adds our desktop, early and only now meeting real hardware. Since milestone 1, `/home`, `/var` and the settings file live on the data partition and survive every update and rollback, but a preview can still break, so never install it on a disk holding anything you need. Each merge to `main` replaces the preview.

## Get the images

Until the first preview is published (roadmap M3.4), the newest images come from CI (M3.6). Every merge to `main` keeps the image it has just started in its tests, for 14 days:

1. Open [the CI runs on `main`](https://github.com/alimardon123/edel/actions/workflows/ci.yml?query=branch%3Amain) and click the newest run with a green tick. You need to be logged in to GitHub.
2. Under **Artifacts** at the bottom, download `edel-try-x86_64`. It is a zip holding `edel-x86_64.img.gz` and `SHA256SUMS`, and the run's summary lists its size.
3. Unzip it. Keep the `.img.gz` file as it is for a USB stick; unpack one (with 7-Zip on Windows, `gunzip` elsewhere) for VirtualBox or QEMU.

Once a preview exists, the same files are on its release page. A merge whose pull request's run already built and tested the very same code keeps no artifact of its own, as it publishes that build: take its files from the preview.

## Which file do I need?

| You want to | Download |
|---|---|
| Try or install Edel OS from a USB stick of 4 GB or more, or start it in VirtualBox or QEMU (UEFI); with a screen it starts the desktop, with none a text console | `edel-x86_64.img.gz` |
| Try or install Edel OS from a Ventoy stick beside other systems, or from a DVD; nothing you change is kept after a restart | `edel-x86_64.iso` |
| Run it on a cloud or a VM host that takes qcow2 disks | `edel-x86_64.qcow2` |
| Use the base as a container image (`docker import`) | `edel-container-x86_64.tar.gz` |

The stick carries the desktop with the store, the text editor and the files app. Firefox is in the launcher from the start and downloads by itself the first time the stick is online; on a connection with limited data it waits for your word, and a click on it is that word. An install from the stick takes all of them along. `app install NAME` in the terminal installs any other app or terminal tool, and the stick's time zone, place, name and add-ons are yours to change while you try it.

`release.toml` and `release.toml.sig` are the signed list: every file's sha256 sum, and the list `edel update` reads. The update images and add-ons a machine takes by itself, with every image's package list, bill of materials and security notes, are in the release's parts, a release of their own named after it with `-parts` (`preview-parts` for the preview).

## From a Ventoy stick

[Ventoy](https://www.ventoy.net) keeps many systems on one stick as plain files. `edel-x86_64.iso` is one of them (roadmap M8.95): it holds the same system as the stick image, the desktop and the laptops' Wi-Fi packs included, and starts it as it is.

1. Copy `edel-x86_64.iso` onto the Ventoy stick, beside the other systems' ISOs.
2. Start the computer from the stick, with Secure Boot off as below, and pick `edel-x86_64.iso` in Ventoy's menu. When Ventoy then asks how to start it, pick Boot in normal mode.
3. The desktop shows by itself, logged in as `live`. Everything you change is kept in the computer's memory only, so it is gone after a restart, and the system cannot be updated. Install Edel OS, first in the panel, installs it onto the computer's own disk, as from the stick image.

To carry your own Edel OS from computer to computer, with your files, apps and updates kept, write the stick image (`edel-x86_64.img.gz`) to a stick of its own instead. The same ISO also starts from a DVD, or from a stick it is written to as the stick image is.

## Your own Edel OS on a USB disk, and from it onto other computers

Edel OS can live on a USB disk or a fast stick for good, as a full system with your own account, files and apps (roadmap M8.99).

1. Start from the stick image, open Install Edel OS and pick the other USB disk under Where to install. It is erased. Every laptop's Wi-Fi files go onto it, so it works in any computer.
2. Start any computer from that disk and log in with your own password. Updates and rollback work as on a computer's own disk.
3. To give a computer its own Edel OS, open Settings, System, Install Edel on another computer. Answer the questions, check the plan and type your own password. That computer gets a clean Edel OS with a new account; your files stay on the USB disk.

## The desktop on a laptop, from a USB stick

The stick touches only itself: nothing is written to the laptop's disk.

1. Write `edel-x86_64.img.gz` to a USB stick of 4 GB or more; Firefox needs one of 8 GB. This erases the stick.
   - On Windows: [Rufus](https://rufus.ie) or [balenaEtcher](https://etcher.balena.io), both of which write `.img.gz` files as they are (from memory; in Rufus pick the file and keep "DD image" if it asks).
   - On Linux: `gunzip -c edel-x86_64.img.gz | sudo dd of=/dev/sdX bs=4M conv=fsync`, with `sdX` the stick (check with `lsblk`).
2. If Windows on the laptop uses BitLocker or device encryption, have its recovery key at hand: changing Secure Boot can make Windows ask for it once.
3. Turn Secure Boot off in the laptop's firmware settings (Edel OS is not signed for it yet). On an HP laptop, such as the HP 250 G8, F10 at power on opens the settings and F9 the list of boot devices (from memory).
4. Start the laptop from the stick. After a little while the desktop shows by itself, logged in as a person called `live`: the stick makes `live` on its own data partition, so the desktop needs no login. Super (the Windows key) opens the launcher, Super+T a terminal, and Super+Y tiles the windows.
5. Turn the laptop off and put the stick into any computer: its small FAT partition holds `EFI/edel/report.toml`, a report of your hardware written at every start. Attach it to an issue at <https://github.com/alimardon123/edel/issues> with the laptop's model, and say what worked: the screen, the touchpad, Wi-Fi, sound, sleep. The report's `[[basics]]` rows list what to check: each has `works = "not answered"`, which you set to `"yes"` or `"no"`. Copy the file off the stick before setting the answers: the stick writes it again at every start.

The report holds the release, the kernel, how long the start took, the memory in use, every PCI device with its driver, the kernel log, and the last lines of the system log and of the desktop's log from the time before, which name the apps and windows that opened. It never holds your files. It also holds the machine's model, the start and the memory in use measured as CI's budgets measure them, the compositor's frame times and the `[[basics]]` rows. Reports that arrive are listed in [Hardware reports](hardware.md).

## The desktop in VirtualBox

1. Unpack `edel-x86_64.img.gz` to `edel-x86_64.img` (7-Zip on Windows).
2. Turn it into a VirtualBox disk: `VBoxManage convertfromraw edel-x86_64.img edel.vdi --format VDI` (on Windows, `VBoxManage.exe` is in VirtualBox's folder, usually `C:\Program Files\Oracle\VirtualBox`).
3. Make a new virtual machine: type Linux, version Other Linux (64-bit), 2 GB of memory or more and 2 processors, with `edel.vdi` as its existing disk.
4. In its settings, under System, turn on **Enable EFI**; under Display, pick the **VMSVGA** graphics controller with 128 MB of video memory. The image carries VMSVGA's driver (`vmwgfx`) and Mesa's for it.
5. Start it. Nobody has an account on the new disk, so the desktop logs `live` in by itself, as on a stick.

## The desktop in QEMU

On Linux: unpack the image, then

```sh
qemu-system-x86_64 -machine q35,accel=kvm -m 2048 -smp 2 \
  -bios /usr/share/ovmf/OVMF.fd -vga std \
  -drive file=edel-x86_64.img,format=raw,if=virtio
```

## The console in a virtual machine

On Linux with QEMU and OVMF (`sudo apt install qemu-system-x86 ovmf` on Debian or Ubuntu):

```sh
gunzip edel-x86_64.img.gz
qemu-system-x86_64 -machine q35,accel=kvm -m 1024 -smp 2 \
  -bios /usr/share/ovmf/OVMF.fd \
  -drive file=edel-x86_64.img,format=raw,if=virtio \
  -nic user,model=virtio-net-pci,hostfwd=tcp:127.0.0.1:2222-:22 \
  -nographic
```

The image has no user and no password. With nothing more, its console asks for the first person at the first start: a username, then a password or an ssh key, and that person is an administrator. To skip the question, or to set up many machines alike, bring a settings file instead. Make one with your ssh key, and give it to the first boot on a small disk labelled `EDEL-SEED`:

```sh
cat >settings.toml <<EOF
format = 1

[users.me]
admin = true
ssh_keys = ["$(cat ~/.ssh/id_ed25519.pub)"]

[users.root]
ssh_keys = ["$(cat ~/.ssh/id_ed25519.pub)"]
EOF
mkfs.vfat -C seed.img 1024 -n EDEL-SEED && mcopy -i seed.img settings.toml ::/
```

Add `-drive file=seed.img,format=raw,if=virtio` to the QEMU line, start it, and log in with `ssh -p 2222 me@127.0.0.1`; `edel settings export` works as `me`. Commands that change the machine, such as `edel update` and `edel settings set network.hostname=mine`, need root: as an administrator, run them with `doas`, such as `doas edel settings set network.hostname=mine`; `edel update` and `edel rollback` then ask your password first (roadmap M6.5). Or log in as root with `ssh -p 2222 root@127.0.0.1`.

## Updates

A machine checks a release with `edel update --check URL` and installs it with `edel update URL`, where URL is a `release.toml`; the preview's is `https://github.com/alimardon123/edel/releases/download/preview/release.toml`. The update goes into the other slot and is confirmed on the next start; a start that fails three times, hangs or freezes comes back on the previous slot by itself. `edel rollback` goes back by hand.
