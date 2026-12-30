#!/usr/bin/env bash
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
DEST_DIR="${HOME}/.local/bin"

mkdir -p "${DEST_DIR}"
echo "Building clover-lsp via Nix from ${REPO_ROOT}..."
nix build "${REPO_ROOT}#clover-lsp" -L --show-trace --out-link "${REPO_ROOT}/.clover-lsp-result"

install -m 755 "${REPO_ROOT}/.clover-lsp-result/bin/clover-lsp" "${DEST_DIR}/clover-lsp"
rm -f "${REPO_ROOT}/.clover-lsp-result"

echo "Installed clover-lsp to ${DEST_DIR}/clover-lsp"
