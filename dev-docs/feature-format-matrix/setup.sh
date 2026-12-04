#!/bin/sh
# Create the page's Python environment inside this directory (nothing is written to $HOME).
set -e
cd "$(dirname "$0")"
uv sync
.venv/bin/python -m ipykernel install --prefix "$PWD/.venv" --name python3
echo "Render with:"
echo "  JUPYTER_PATH=\$PWD/.venv/share/jupyter PATH=\$PWD/.venv/bin:\$PATH q2 render index.qmd"
