#!/bin/sh
# Empaquette les binaires compilés (/out/bin/<cible>/rmm-agent) en .deb et .rpm (/out/packages),
# puis les paquets factices des essais (/test-packages, hors artefact).
# Usage : package.sh <Cargo.toml du workspace>
set -eu
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$1" | head -n 1)
[ -n "$version" ] || { echo "version introuvable dans $1" >&2; exit 1; }
mkdir -p /out/packages /test-packages
for target in x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu; do
  case "$target" in
    x86_64-*) arch=amd64 ;;
    aarch64-*) arch=arm64 ;;
  esac
  config="/tmp/nfpm-${arch}.yaml"
  sed -e "s|@ARCH@|${arch}|" -e "s|@VERSION@|${version}|" -e "s|@BINARY@|/out/bin/${target}/rmm-agent|" \
    build/agent-linux/nfpm.yaml > "$config"
  for packager in deb rpm; do
    nfpm package --config "$config" --packager "$packager" --target /out/packages/
  done
done
for packager in deb rpm; do
  nfpm package --config build/agent-linux/test-package.yaml --packager "$packager" --target /test-packages/
  nfpm package --config build/agent-linux/test-package-lent.yaml --packager "$packager" --target /test-packages/
done
ls -l /out/packages /test-packages
