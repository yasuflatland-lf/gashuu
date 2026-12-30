#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/../.."
mkdir -p coverage
rm -f coverage/raw.info

MISE_ENV=coverage mise exec -- cargo llvm-cov nextest \
  -p gashuu-core -p gashuu --features gashuu-core/testing \
  --profile ci --lcov --output-path coverage/raw.info
