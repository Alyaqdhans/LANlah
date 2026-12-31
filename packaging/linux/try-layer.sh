#!/usr/bin/env bash
# Tries the RPM package on a system that is one whole, such as Bazzite and Silverblue: how it gets
# there without a restart, and how LANlah replaces itself.
#
#   packaging/linux/try-layer.sh <package> <version> <newer package> <newer version>
#
# Starts Fedora CoreOS in a virtual machine, which works in the same way and has no desktop. It
# needs KVM, qemu-system-x86, qemu-utils and xz. Everything is made in a temporary folder.
set -euo pipefail

old=$(realpath "$1") version=$2 new=$(realpath "$3") newer=$4
folder=$(mktemp -d)
streams=https://builds.coreos.fedoraproject.org/streams/stable.json

stop() {
  if [ -s "$folder/pid" ]; then kill "$(cat "$folder/pid")" 2> /dev/null || true; fi
  rm -rf "$folder"
}
trap stop EXIT

# The disk, compared with what the project says about it.
curl --fail --silent --show-error --location --retry 5 "$streams" > "$folder/streams.json"
about() { jq -r ".architectures.x86_64.artifacts.qemu.formats.\"qcow2.xz\".disk.$1" "$folder/streams.json"; }
curl --fail --silent --show-error --location --retry 5 "$(about location)" > "$folder/disk.qcow2.xz"
echo "$(about sha256)  $folder/disk.qcow2.xz" | sha256sum --check
xz --decompress "$folder/disk.qcow2.xz"
qemu-img resize "$folder/disk.qcow2" 20G > /dev/null

# Somebody who may do everything, and nobody who fetches updates in between.
ssh-keygen -q -t ed25519 -N "" -f "$folder/key"
cat > "$folder/start.ign" <<IGNITION
{
  "ignition": {"version": "3.4.0"},
  "passwd": {"users": [{"name": "core", "sshAuthorizedKeys": ["$(cat "$folder/key.pub")"]}]},
  "systemd": {"units": [{"name": "zincati.service", "mask": true}]}
}
IGNITION
qemu-system-x86_64 -enable-kvm -cpu host -smp 4 -m 6144 -display none -daemonize \
  -pidfile "$folder/pid" -serial "file:$folder/serial.txt" \
  -drive "file=$folder/disk.qcow2,if=virtio" \
  -fw_cfg "name=opt/com.coreos/config,file=$folder/start.ign" \
  -nic user,model=virtio,hostfwd=tcp:127.0.0.1:2222-:22

options=(-i "$folder/key" -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null
  -o LogLevel=ERROR -o ConnectTimeout=5)
inside() { ssh "${options[@]}" -p 2222 core@127.0.0.1 "$@"; }
awake() {
  for _ in $(seq 60); do
    if inside true 2> /dev/null; then return; fi
    sleep 5
  done
  echo "::error::The system does not start"
  tail -40 "$folder/serial.txt"
  return 1
}
# Another start has another number.
restart() {
  local before
  before=$(inside cat /proc/sys/kernel/random/boot_id)
  inside sudo systemctl reboot || true
  for _ in $(seq 60); do
    sleep 5
    if [ "$(inside cat /proc/sys/kernel/random/boot_id 2> /dev/null || echo "$before")" != "$before" ]; then return; fi
  done
  echo "::error::The system does not come back"
  tail -40 "$folder/serial.txt"
  return 1
}
is_there() {
  test "$(inside rpm --query --queryformat '%{VERSION}' lanlah)" = "$1"
  inside /usr/bin/lanlah --version
}

awake
inside rpm-ostree --version | head -3
scp "${options[@]}" -P 2222 "$old" core@127.0.0.1:/var/tmp/old.rpm
scp "${options[@]}" -P 2222 "$new" core@127.0.0.1:/var/tmp/new.rpm

echo "::group::Install it as the guide says, without a restart"
inside sudo rpm-ostree install --apply-live /var/tmp/old.rpm
is_there "$version"
echo "::endgroup::"

echo "::group::It is still there after a restart"
restart
is_there "$version"
echo "::endgroup::"

echo "::group::LANlah replaces itself while everything runs"
# Whoever has all rights already is not asked for a password.
inside sudo /usr/bin/lanlah --swap /var/tmp/new.rpm
is_there "$newer"
inside rpm-ostree status
restart
is_there "$newer"
echo "::endgroup::"

echo "::group::A change of the system waits, so the new version waits as well"
inside sudo rpm-ostree override remove nano nano-default-editor || inside sudo rpm-ostree override remove nano
code=0
inside sudo /usr/bin/lanlah --swap /var/tmp/old.rpm || code=$?
test "$code" = 75
is_there "$newer"
inside rpm --query nano
restart
is_there "$version"
if inside rpm --query nano; then exit 1; fi
echo "::endgroup::"

echo "::group::What is no package changes nothing"
inside "echo nonsense > /var/tmp/broken.rpm"
if inside sudo /usr/bin/lanlah --swap /var/tmp/broken.rpm; then exit 1; fi
is_there "$version"
echo "::endgroup::"
echo "updated to $newer on a system that is one whole"
