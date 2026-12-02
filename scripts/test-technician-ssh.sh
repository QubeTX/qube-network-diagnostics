#!/usr/bin/env bash
# Disposable Linux CI runner. Exercise resize and keyboard input through an
# actual SSH PTY while binding the test daemon only to the loopback interface.
set -euo pipefail
binary=$(realpath "${1:?supply the built ND-300 binary}")
test_dir=$(mktemp -d "$HOME/.nd300-ssh-test.XXXXXXXX")
pid=
cleanup() {
  if [[ -n "$pid" ]]; then sudo kill "$pid" 2>/dev/null || true; fi
  rm -rf -- "$test_dir"
}
trap cleanup EXIT
ssh-keygen -q -t ed25519 -N '' -f "$test_dir/host"
ssh-keygen -q -t ed25519 -N '' -f "$test_dir/client"
port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
printf '[127.0.0.1]:%s %s\n' "$port" "$(cat "$test_dir/host.pub")" > "$test_dir/known_hosts"
cat > "$test_dir/sshd_config" <<EOF
ListenAddress 127.0.0.1
Port $port
HostKey $test_dir/host
PidFile $test_dir/pid
AuthorizedKeysFile $test_dir/client.pub
AllowUsers $(id -un)
UsePAM yes
PasswordAuthentication no
KbdInteractiveAuthentication no
PermitRootLogin no
DisableForwarding yes
EOF
sudo mkdir -p /run/sshd
sudo /usr/sbin/sshd -f "$test_dir/sshd_config" -E "$test_dir/sshd.log"
for _ in {1..50}; do [[ -s "$test_dir/pid" ]] && break; sleep 0.1; done
pid=$(cat "$test_dir/pid")
"${ND300_PTY_PYTHON:-python3}" scripts/test-technician-terminal.py ssh -F /dev/null -tt -p "$port" \
  -i "$test_dir/client" -o BatchMode=yes -o IdentitiesOnly=yes \
  -o UserKnownHostsFile="$test_dir/known_hosts" -o StrictHostKeyChecking=yes 127.0.0.1 "$binary"
