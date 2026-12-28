#!/bin/sh
set -eu
cd "$(dirname "$0")"
: "${ZIG:=zig}"
OUT="$PWD/dist"
TOOLS="$PWD/target/zig-tools"
mkdir -p "$OUT" "$TOOLS"
rm -f "$OUT/SHA256SUMS"

cat > "$TOOLS/cc" <<'EOF'
#!/bin/sh
original=$#
while [ "$original" -gt 0 ]; do
    case "$1" in
        --target=*|-Wl,--fix-cortex-a53-843419) ;;
        *) set -- "$@" "$1" ;;
    esac
    shift
    original=$((original - 1))
done
exec zig cc -target "$JARVIS_ZIG_TARGET" "$@"
EOF
cat > "$TOOLS/ar" <<'EOF'
#!/bin/sh
exec zig ar "$@"
EOF
chmod +x "$TOOLS/cc" "$TOOLS/ar"

for arch in ${PLUGIN_ARCHES:-arm64 armv7}; do
    case "$arch" in
        arm64)
            target=aarch64-unknown-linux-musl
            export JARVIS_ZIG_TARGET=aarch64-linux-musl
            ;;
        armv7)
            target=armv7-unknown-linux-musleabihf
            export JARVIS_ZIG_TARGET=arm-linux-musleabihf
            ;;
        *) echo "Unknown arch: $arch" >&2; exit 1 ;;
    esac
    env_target=$(printf '%s' "$target" | tr - _)
    export "CC_$env_target=$TOOLS/cc" "AR_$env_target=$TOOLS/ar"
    cargo build --locked --release --target "$target" -p plugin
    stage="$TOOLS/pkg-$arch"
    rm -rf "$stage"
    mkdir -p "$stage"
    cp "target/$target/release/plugin" "$stage/plugin"
    chmod 700 "$stage/plugin"
    sed "s/\"arch\": *\"arm64\"/\"arch\": \"$arch\"/" plugin.json > "$stage/plugin.json"
    grep -q "\"arch\": \"$arch\"" "$stage/plugin.json"
    zip_path="$OUT/jarvis-plugin-$arch.zip"
    rm -f "$zip_path"
    (cd "$stage" && zip -q "$zip_path" plugin plugin.json)
    echo "Built $zip_path"
done
(cd "$OUT" && sha256sum jarvis-plugin-*.zip > SHA256SUMS)
