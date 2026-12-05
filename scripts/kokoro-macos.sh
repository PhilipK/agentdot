#!/bin/bash
# Set up Kokoro-FastAPI on a Mac as the text to speech server for read aloud: run from source on
# Apple Silicon, on 127.0.0.1:8880, by a LaunchAgent that starts it at login.
#
#   scripts/kokoro-macos.sh              install, or update to KOKORO_REF, and start it
#   scripts/kokoro-macos.sh --uninstall  stop it and remove it
#
# KOKORO_DEVICE=cpu runs it on the processor instead of the GPU (mps).
set -euo pipefail

REPO=https://github.com/remsky/Kokoro-FastAPI.git
REF=${KOKORO_REF:-v0.9.2}
DEVICE=${KOKORO_DEVICE:-mps}
PORT=8880
DIR="$HOME/Library/Application Support/kokoro-tts"
LABEL=net.local.kokoro-tts
PLIST="$HOME/Library/LaunchAgents/$LABEL.plist"
LOG="$HOME/Library/Logs/kokoro-tts.log"
DOMAIN="gui/$(id -u)"

die() { echo "kokoro: $*" >&2; exit 1; }

stop() { launchctl bootout "$DOMAIN/$LABEL" 2>/dev/null || true; }

if [ "${1:-}" = --uninstall ]; then
    stop
    rm -f "$PLIST"
    rm -rf "$DIR"
    echo "kokoro: removed (the log, $LOG, is left)"
    exit 0
fi

[ "$(uname -s)" = Darwin ] || die "this is for macOS"
# PyTorch has no builds for Intel Macs past 2.2, and Kokoro-FastAPI needs a newer one.
[ "$(uname -m)" = arm64 ] || die "needs an Apple Silicon Mac; on an Intel Mac use Docker (see docs/guide.md)"
command -v git >/dev/null || die "git is missing: xcode-select --install"
command -v uv >/dev/null || die "uv is missing: brew install uv"

if lsof -nP -iTCP:$PORT -sTCP:LISTEN >/dev/null 2>&1 && ! launchctl print "$DOMAIN/$LABEL" >/dev/null 2>&1; then
    die "something else listens on port $PORT already"
fi

echo "kokoro: fetching Kokoro-FastAPI $REF"
if [ -d "$DIR/.git" ]; then
    git -C "$DIR" fetch -q --depth 1 origin tag "$REF"
    git -C "$DIR" checkout -q "$REF"
else
    mkdir -p "$(dirname "$DIR")"
    git clone -q --depth 1 --branch "$REF" "$REPO" "$DIR"
fi
cd "$DIR"

echo "kokoro: installing Python and its packages (the first time downloads about 1 GB)"
[ -d .venv ] || uv venv -q --python 3.12
# No extra: torch comes from PyPI, whose macOS builds include MPS, at the version upstream tests.
uv pip install -q -e . "torch==2.8.0"

echo "kokoro: downloading the model"
.venv/bin/python docker/scripts/download_model.py --output api/src/models/v1_0

cat > serve.sh <<EOF
#!/bin/bash
# Started by the LaunchAgent $LABEL; written by agentimals' scripts/kokoro-macos.sh.
cd "\$(dirname "\$0")" || exit 1
export PYTHONPATH="\$PWD:\$PWD/api" MODEL_DIR=src/models VOICES_DIR=src/voices/v1_0 WEB_PLAYER_PATH="\$PWD/web"
export USE_GPU=$([ "$DEVICE" = cpu ] && echo false || echo true) DEVICE_TYPE=$DEVICE
# Operations MPS lacks fall back to the processor instead of failing.
export PYTORCH_ENABLE_MPS_FALLBACK=1
exec .venv/bin/python -m uvicorn api.src.main:app --host 127.0.0.1 --port $PORT
EOF
chmod +x serve.sh

esc() { sed -e 's/&/\&amp;/g' -e 's/</\&lt;/g' -e 's/>/\&gt;/g' <<<"$1"; }
mkdir -p "$(dirname "$PLIST")" "$(dirname "$LOG")"
cat > "$PLIST" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>$LABEL</string>
  <key>ProgramArguments</key>
  <array><string>$(esc "$DIR/serve.sh")</string></array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><dict><key>SuccessfulExit</key><false/></dict>
  <key>ThrottleInterval</key><integer>10</integer>
  <key>ProcessType</key><string>Background</string>
  <key>StandardOutPath</key><string>$(esc "$LOG")</string>
  <key>StandardErrorPath</key><string>$(esc "$LOG")</string>
</dict>
</plist>
EOF

stop
launchctl bootstrap "$DOMAIN" "$PLIST" || die "launchctl bootstrap failed"

echo "kokoro: starting on port $PORT (the first start takes a while)"
for _ in $(seq 1 120); do
    if curl -sf "http://127.0.0.1:$PORT/health" >/dev/null 2>&1; then
        break
    fi
    sleep 1
done
curl -sf "http://127.0.0.1:$PORT/health" >/dev/null 2>&1 || die "not up after two minutes; see $LOG"

test_wav="${TMPDIR:-/tmp}/kokoro-test.wav"
if curl -sf -o "$test_wav" -H 'Content-Type: application/json' \
    -d '{"model":"kokoro","voice":"am_puck","input":"Hello from the fox.","response_format":"wav"}' \
    "http://127.0.0.1:$PORT/v1/audio/speech"; then
    afplay "$test_wav" || true
    echo "kokoro: ready. Turn on read_aloud in the agentimals config."
else
    echo "kokoro: up, but speech failed; see $LOG" >&2
fi
rm -f "$test_wav"
