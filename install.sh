#!/bin/sh
# safeimg installer: puts one static binary on your PATH, and (optionally) the Claude Code skill and MCP entry.
#   curl -fsSL https://raw.githubusercontent.com/babang1da/safeimg/main/install.sh | sh
# Options (env): SAFEIMG_REPO=babang1da/safeimg  SAFEIMG_VERSION=latest  SAFEIMG_BIN_DIR=$HOME/.local/bin  SAFEIMG_NO_SKILL=1  SAFEIMG_MCP=1
# Linux x86-64 only (Rattle targets x86-64 Linux; macOS/Windows: use Docker or WSL).
set -eu
REPO=${SAFEIMG_REPO:-babang1da/safeimg}
VER=${SAFEIMG_VERSION:-latest}
BIN_DIR=${SAFEIMG_BIN_DIR:-$HOME/.local/bin}
[ "$(uname -s)" = Linux ] && [ "$(uname -m)" = x86_64 ] || { echo "safeimg: needs Linux x86-64 (use Docker or WSL elsewhere)" >&2; exit 1; }
if [ "$VER" = latest ]; then base="https://github.com/$REPO/releases/latest/download"; else base="https://github.com/$REPO/releases/download/$VER"; fi
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
echo "safeimg: downloading $base/safeimg-linux-x86_64"
curl -fsSL "$base/safeimg-linux-x86_64" -o "$tmp/safeimg"
curl -fsSL "$base/safeimg-linux-x86_64.sha256" -o "$tmp/safeimg.sha256"
want=$(cut -d' ' -f1 "$tmp/safeimg.sha256"); got=$(sha256sum "$tmp/safeimg" | cut -d' ' -f1)
[ "$want" = "$got" ] || { echo "safeimg: checksum mismatch, not installing" >&2; exit 1; }
mkdir -p "$BIN_DIR"; install -m 0755 "$tmp/safeimg" "$BIN_DIR/safeimg"
echo "safeimg: installed $BIN_DIR/safeimg ($("$BIN_DIR/safeimg" version))"
case ":$PATH:" in *":$BIN_DIR:"*) ;; *) echo "safeimg: add $BIN_DIR to your PATH";; esac
if [ -z "${SAFEIMG_NO_SKILL:-}" ] && [ -d "$HOME/.claude" ]; then
  mkdir -p "$HOME/.claude/skills/safeimg"
  curl -fsSL "https://raw.githubusercontent.com/$REPO/main/SKILL.md" -o "$HOME/.claude/skills/safeimg/SKILL.md" && echo "safeimg: installed Claude Code skill (~/.claude/skills/safeimg)"
fi
if [ -n "${SAFEIMG_MCP:-}" ] && command -v claude >/dev/null 2>&1; then
  claude mcp add safeimg -- "$BIN_DIR/safeimg" mcp && echo "safeimg: registered MCP server 'safeimg'"
fi
echo "safeimg: try   safeimg check some-image.jpg --json"
