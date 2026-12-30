#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
DEST_DIR="${HOME}/.local/bin"

mkdir -p "${DEST_DIR}"
echo "Building clover-lsp in direnv/Cargo dev environment from ${REPO_ROOT}..."
if command -v direnv >/dev/null 2>&1; then
  direnv exec "${REPO_ROOT}" cargo build --manifest-path "${REPO_ROOT}/Cargo.toml" --release -p clover-lsp
else
  cargo build --manifest-path "${REPO_ROOT}/Cargo.toml" --release -p clover-lsp
fi

install -m 755 "${REPO_ROOT}/target/release/clover-lsp" "${DEST_DIR}/clover-lsp"
echo "Installed dev clover-lsp to ${DEST_DIR}/clover-lsp"
