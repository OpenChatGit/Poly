#!/usr/bin/env bash
# Run a Poly project in a Linux container and display it on the macOS desktop
# through XQuartz. Defaults to the bundled sample; pass a project path to run
# another one.
#
#   ./scripts/run-linux-on-macos.sh                     # run samples/poly-sample
#   ./scripts/run-linux-on-macos.sh path/to/project     # run another project
#   ./scripts/run-linux-on-macos.sh --rebuild           # rebuild the poly CLI
#   ./scripts/run-linux-on-macos.sh --down              # remove the container
#
# Requires Docker Desktop and XQuartz (https://www.xquartz.org/) with
# XQuartz -> Settings -> Security -> "Allow connections from network clients"
# turned on.
#
# Desktop notifications need a D-Bus session bus and a notification daemon,
# neither of which a bare container has. This script starts a private session
# bus and dunst inside the container, so `poly.notification.show()` draws on the
# same XQuartz display as the app window instead of failing to connect.

set -euo pipefail

CONTAINER="poly-linux-x11"
IMAGE="ubuntu:24.04"
REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# The host checkout is bind-mounted read-write at WORKDIR so host edits are
# visible immediately. node_modules lives in a named volume and the Cargo target
# directory is /build-target, both off the host, so the working tree stays clean.
WORKDIR="/src"
BINARY="/build-target/debug/poly"

# Run a command inside the container with its output teed into /tmp/poly.log,
# which PID 1 tails to stdout. `docker logs -f $CONTAINER` therefore shows the
# same progress this script prints, so long steps are not a black box.
# The caller still receives the output, and the command's own exit status is
# preserved rather than tee's.
run_streamed() {
  docker exec "$CONTAINER" bash -c \
    'set -o pipefail; { '"$1"'; } 2>&1 | tee -a /tmp/poly.log'
}

# Write a marker into the streamed log so `docker logs` shows step boundaries.
note() {
  docker exec "$CONTAINER" bash -c "printf '\\n==> %s\\n' '$1' >> /tmp/poly.log" 2>/dev/null || true
}

info() { printf '\033[36m==>\033[0m %s\n' "$*"; }
fail() { printf '\033[31merror:\033[0m %s\n' "$*" >&2; exit 1; }

PROJECT_REL="samples/poly-sample"
REBUILD=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    --down)
      docker rm -f "$CONTAINER" >/dev/null 2>&1 || true
      info "Removed $CONTAINER"
      exit 0
      ;;
    --help|-h)
      sed -n '2,12p' "$0" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    --rebuild) REBUILD=1 ;;
    -*) fail "Unknown option: $1" ;;
    *) PROJECT_REL="${1#./}" ;;
  esac
  shift
done

PROJECT_PATH="$REPO_ROOT/$PROJECT_REL"
SAMPLE="$WORKDIR/$PROJECT_REL"

[[ -f "$PROJECT_PATH/poly.toml" ]] \
  || fail "No poly.toml in '$PROJECT_REL'. Pass the path to a Poly project."

command -v docker >/dev/null || fail "docker not found"
docker info >/dev/null 2>&1 || fail "Docker daemon is not running. Start Docker Desktop."

# --------------------------------------------------------------- XQuartz ----
pgrep -x X11.bin >/dev/null \
  || fail "XQuartz is not running. Open /Applications/Utilities/XQuartz.app"

lsof -nP -iTCP:6000 -sTCP:LISTEN >/dev/null 2>&1 || fail \
  "XQuartz is not accepting network connections.
Turn on XQuartz -> Settings -> Security -> 'Allow connections from network clients',
then restart XQuartz."

# A wedged XQuartz still accepts TCP but never answers, and then no window can
# appear. Probe it with a timeout so a hung server is reported instead of hanging.
if command -v perl >/dev/null; then
  DISPLAY=:0 perl -e 'alarm 10; exec @ARGV' /opt/X11/bin/xdpyinfo >/dev/null 2>&1 \
    || fail "XQuartz is not responding. Quit and restart XQuartz, then run this again."
else
  DISPLAY=:0 /opt/X11/bin/xdpyinfo >/dev/null 2>&1 \
    || fail "XQuartz is not responding. Quit and restart XQuartz, then run this again."
fi
info "XQuartz is up"

# ------------------------------------------------------- X authority cookie ----
# Containers reach XQuartz through Docker Desktop's proxy, so the server sees
# every client as 127.0.0.1. An IP-based "xhost +<container-ip>" rule therefore
# never matches, and the client is rejected with "Authorization required".
# A FamilyWild MIT-MAGIC-COOKIE matches any address. The cookie changes whenever
# XQuartz restarts, so it is regenerated on every run.
COOKIE="$(xauth list 2>/dev/null | awk '
  $2 == "MIT-MAGIC-COOKIE-1" && $1 ~ /:0$/ {
    if ($1 ~ /unix:0$/) { local = $3 }
    if (any == "") { any = $3 }
  }
  END { print (local != "" ? local : any) }
')"
[[ -n "$COOKIE" ]] \
  || fail "Could not read an X authority cookie for display :0. Restart XQuartz and try again."

python3 - "$COOKIE" <<'PY'
import struct, sys
cookie = bytes.fromhex(sys.argv[1])
name = b"MIT-MAGIC-COOKIE-1"
entry  = struct.pack(">H", 0xFFFF)        # FamilyWild: match any address
entry += struct.pack(">H", 0) + b""       # address (unused)
entry += struct.pack(">H", 0) + b""       # display number (unused)
entry += struct.pack(">H", len(name)) + name
entry += struct.pack(">H", len(cookie)) + cookie
open("/tmp/poly-Xauthority", "wb").write(entry)
PY
info "Prepared X authority cookie"

# ------------------------------------------------------------- container ----
if docker inspect "$CONTAINER" >/dev/null 2>&1; then
  # Earlier versions started `sleep infinity` as PID 1, which cannot stream the
  # app log to `docker logs`. Recreate those once so logging works.
  if ! docker inspect "$CONTAINER" --format '{{join .Config.Cmd " "}}' | grep -q 'tail -F /tmp/poly.log'; then
    info "Recreating $CONTAINER so docker logs receives the app output"
    docker rm -f "$CONTAINER" >/dev/null
  fi
fi

if docker inspect "$CONTAINER" >/dev/null 2>&1; then
  docker start "$CONTAINER" >/dev/null
else
  info "Creating $CONTAINER; the first run installs dependencies and takes a few minutes"
  docker run -d --name "$CONTAINER" \
    --shm-size=2g \
    -v "$REPO_ROOT":$WORKDIR \
    -v /tmp/.X11-unix:/tmp/.X11-unix \
    -w $WORKDIR \
    -e CARGO_TARGET_DIR=/build-target \
    -v poly-node-modules:$SAMPLE/node_modules \
    "$IMAGE" bash -c 'touch /tmp/poly.log; exec tail -F /tmp/poly.log' >/dev/null
fi
docker cp /tmp/poly-Xauthority "$CONTAINER":/root/.Xauthority >/dev/null
info "Container $CONTAINER ready"

# ------------------------------------------------------------------- prep ----
# The checkout is bind-mounted read-write so edits made on the host are visible
# in the container immediately. Two paths are kept off the host so the container
# cannot pollute the working tree:
#   * node_modules -> named volume (npm writes here)
#   * Cargo target -> /build-target (CARGO_TARGET_DIR)
# Dependencies are installed with `npm ci`, which resolves strictly from the
# committed package-lock.json and never rewrites it.
info "Container $CONTAINER uses the live checkout at $WORKDIR"

# -------------------------------------------------------------- toolchain ----
if ! docker exec "$CONTAINER" test -x /root/.cargo/bin/cargo; then
  info "Installing build dependencies (this takes a few minutes)"
  note "apt-get install"
  run_streamed 'export DEBIAN_FRONTEND=noninteractive; apt-get update; apt-get install -y \
      build-essential pkg-config libssl-dev curl ca-certificates \
      libgtk-3-dev libwebkit2gtk-4.1-dev \
      libayatana-appindicator3-dev librsvg2-dev libxdo-dev \
      libgl1 libegl1 libgles2 libgbm1 libgl1-mesa-dri x11-utils curl ca-certificates'

  # Ubuntu 24.04 ships Node 18, which Vite 8 rejects (it needs ^20.19 or
  # >=22.12). NodeSource provides a current Node.
  info "Installing Node.js 22"
  note "nodesource nodejs 22"
  run_streamed 'curl -fsSL https://deb.nodesource.com/setup_22.x | bash - && apt-get install -y nodejs'

  info "Installing Rust"
  note "rustup"
  run_streamed 'curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable'
fi

# ---------------------------------------------------------------- display ----
docker exec "$CONTAINER" bash -c \
  'XAUTHORITY=/root/.Xauthority DISPLAY=host.docker.internal:0 timeout 15 xdpyinfo >/dev/null 2>&1' \
  || fail "The container cannot reach the XQuartz display. Restart XQuartz and run this again."
info "Container can reach the XQuartz display"

# ------------------------------------------------- notifications (D-Bus) ----
# Desktop notifications need a D-Bus session bus and a daemon listening on it. A
# bare container has neither, so `poly.notification.show()` fails with
# "failed to connect to unix:path=/run/user/0/bus: No such file or directory".
# Start a private session bus and dunst inside the container, with dunst drawing
# on the same XQuartz display as the app.
#
# The packages are installed on every run rather than inside the toolchain block
# above: that block is skipped once Cargo exists, so a container built before
# notifications were supported would never pick them up.
NOTIFY_PACKAGES="dbus dbus-x11 dunst libnotify-bin"
if ! docker exec "$CONTAINER" bash -c 'command -v dbus-launch >/dev/null && command -v dunst >/dev/null'; then
  info "Installing notification support (D-Bus + dunst)"
  note "apt-get install $NOTIFY_PACKAGES"
  run_streamed "export DEBIAN_FRONTEND=noninteractive; apt-get update; apt-get install -y $NOTIFY_PACKAGES"
fi

# Both are restarted on every run so a stale bus or socket from a previous run
# cannot linger and be reused.
docker exec "$CONTAINER" bash -c "pkill -f 'dunst' >/dev/null 2>&1 || true; \
  pkill -f 'dbus-daemon --session' >/dev/null 2>&1 || true; \
  rm -rf /tmp/poly-dbus /tmp/poly-dunst.log" >/dev/null 2>&1 || true

docker exec "$CONTAINER" bash -c "
  set -e
  mkdir -p /tmp/poly-dbus
  eval \"\$(dbus-launch --sh-syntax)\"
  printf '%s\n' \"\$DBUS_SESSION_BUS_ADDRESS\" > /tmp/poly-dbus/address
  XAUTHORITY=/root/.Xauthority DISPLAY=host.docker.internal:0 \
    nohup dunst > /tmp/poly-dunst.log 2>&1 &
  # dunst claims org.freedesktop.Notifications asynchronously; wait for it so the
  # first notification is not sent to a bus with no daemon yet listening.
  for _ in \$(seq 1 40); do
    if dbus-send --session --dest=org.freedesktop.DBus --type=method_call \
        --print-reply /org/freedesktop/DBus org.freedesktop.DBus.ListNames \
        2>/dev/null | grep -q 'org.freedesktop.Notifications'; then
      exit 0
    fi
    sleep 0.25
  done
  echo 'dunst did not register with D-Bus:' >&2
  cat /tmp/poly-dunst.log >&2 || true
  exit 1
" || {
  # Notifications are a side feature; a failure here must not stop the app from
  # launching. Say so plainly instead of letting the problem resurface later as
  # an opaque notification error.
  printf '\033[33mwarning:\033[0m %s\n' "could not start D-Bus + dunst in the container." >&2
  printf '         Notification calls will fail with an explanation instead of drawing a toast.\n' >&2
}

DBUS_ADDRESS="$(docker exec "$CONTAINER" cat /tmp/poly-dbus/address 2>/dev/null | tr -d '\r\n' || true)"
if [[ -n "$DBUS_ADDRESS" ]]; then
  DBUS_ENV="DBUS_SESSION_BUS_ADDRESS='$DBUS_ADDRESS'"
  info "Notifications ready (dunst on $DBUS_ADDRESS)"
else
  DBUS_ENV=""
  info "Notifications unavailable; the app will still run"
fi

# ------------------------------------------------------------------ build ----
if [[ $REBUILD -eq 1 ]] || ! docker exec "$CONTAINER" test -x "$BINARY"; then
  info "Building the poly CLI; the first build takes several minutes"
  note "cargo build -p poly-framework"
  run_streamed "cd $WORKDIR && . /root/.cargo/env && cargo build -p poly-framework"
fi

# Only Vite projects need Node dependencies. Check for a real installed package
# rather than the directory: the named volume is mounted as an empty
# node_modules, so testing for the directory would wrongly report success and
# leave `vite: not found`.
if docker exec "$CONTAINER" test -f "$SAMPLE/package.json" \
   && ! docker exec "$CONTAINER" test -x "$SAMPLE/node_modules/.bin/vite"; then
  info "Installing sample frontend dependencies"
  note "npm ci"
  # `npm ci` installs strictly from package-lock.json and never rewrites it,
  # unlike `npm install`, so the host lockfile stays untouched.
  run_streamed "cd $SAMPLE && npm ci --no-audit --no-fund"
fi

# -------------------------------------------------------------------- run ----
docker exec "$CONTAINER" bash -c "pkill -f 'poly run --native' >/dev/null 2>&1 || true" || true
sleep 1

info "Launching the sample app on the XQuartz display"
docker exec -d "$CONTAINER" bash -c "cd $SAMPLE && \
  XAUTHORITY=/root/.Xauthority \
  DISPLAY=host.docker.internal:0 \
  $DBUS_ENV \
  LIBGL_ALWAYS_SOFTWARE=1 \
  nohup $BINARY run --native $SAMPLE >> /tmp/poly.log 2>&1"

sleep 10
if docker exec "$CONTAINER" bash -c "pgrep -f 'poly run --native' >/dev/null"; then
  echo
  info "Running; the 'Poly Sample' window should be on screen."
  info "Logs:   docker logs -f $CONTAINER"
  info "Stop:   docker exec $CONTAINER pkill -f 'poly run --native'"
  info "Remove: $0 --down"
else
  docker exec "$CONTAINER" tail -20 /tmp/poly-run.log || true
  fail "The app exited during startup. See the log above."
fi
