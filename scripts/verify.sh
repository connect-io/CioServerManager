#!/usr/bin/env bash
# Vérification complète de CIO Server Manager (macOS / Linux).
#
#   scripts/verify.sh            vérifications rapides : TS, vitest, fmt, clippy, tests Rust
#   scripts/verify.sh --windows  + vérification de compilation pour Windows (cross-check)
#   scripts/verify.sh --build    + build release (.app/.dmg) et test de lancement
#   scripts/verify.sh --all      tout ce qui précède
#   scripts/verify.sh --strict   échoue si un test d'intégration a été ignoré (outil absent)
#   scripts/verify.sh --launchd  + test réel d'un agent launchd (4D en mode service, macOS)
#
# Code de sortie 0 uniquement si toutes les étapes demandées ont réussi.
# Un résumé est imprimé à la fin ; le détail de chaque étape est dans .verify/<étape>.log

set -uo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
LOGDIR="$ROOT/.verify"
mkdir -p "$LOGDIR"

DO_WINDOWS=0 DO_BUILD=0 STRICT=0 DO_LAUNCHD=0
for arg in "$@"; do
  case "$arg" in
    --windows) DO_WINDOWS=1 ;;
    --build) DO_BUILD=1 ;;
    --all) DO_WINDOWS=1; DO_BUILD=1; [ "$(uname)" = Darwin ] && DO_LAUNCHD=1 ;;
    --strict) STRICT=1 ;;
    --launchd) DO_LAUNCHD=1 ;;
    -h|--help) sed -n '2,12p' "$0"; exit 0 ;;
    *) echo "Option inconnue : $arg" >&2; exit 2 ;;
  esac
done

# --- Environnement ----------------------------------------------------------
# Node >= 18.18 requis : on préfère la version 22 de nvm si la version par défaut est trop ancienne.
node_major() { node -p 'process.versions.node.split(".")[0]' 2>/dev/null || echo 0; }
if [ "$(node_major)" -lt 18 ] && [ -d "$HOME/.nvm/versions/node" ]; then
  NVM_NODE="$(ls -d "$HOME"/.nvm/versions/node/v2[0-9]* 2>/dev/null | sort -V | tail -1)"
  [ -n "$NVM_NODE" ] && export PATH="$NVM_NODE/bin:$PATH"
fi
# Rust installé via Homebrew (rustup) ou via rustup.rs.
for d in /opt/homebrew/opt/rustup/bin /usr/local/opt/rustup/bin "$HOME/.cargo/bin"; do
  [ -d "$d" ] && export PATH="$d:$PATH"
done

RESULTS=()
FAILED=0
step() { # step <nom> <commande...>
  local name="$1"; shift
  local log="$LOGDIR/$name.log"
  printf '▶ %-22s' "$name"
  local start=$SECONDS
  if "$@" >"$log" 2>&1; then
    printf 'OK    (%ss)\n' $((SECONDS - start))
    RESULTS+=("OK     $name")
  else
    printf 'ÉCHEC (%ss) → %s\n' $((SECONDS - start)) "$log"
    tail -n 40 "$log" | sed 's/^/    /'
    RESULTS+=("ÉCHEC  $name  ($log)")
    FAILED=1
  fi
}

echo "== Outils =="
command -v node >/dev/null || { echo "node introuvable (>= 18.18 requis)"; exit 1; }
command -v cargo >/dev/null || { echo "cargo introuvable (installer Rust via rustup)"; exit 1; }
[ "$(node_major)" -ge 18 ] || { echo "Node $(node -v) trop ancien (>= 18.18 requis)"; exit 1; }
echo "node $(node -v) · $(cargo --version) · $(rustc --version | cut -d' ' -f2)"
for t in nginx pg_ctl initdb; do
  if command -v "$t" >/dev/null; then echo "  $t : $(command -v "$t")"; else echo "  $t : absent (test d'intégration correspondant ignoré)"; fi
done
echo

# --- Frontend ---------------------------------------------------------------
echo "== Frontend =="
if [ ! -d node_modules ] || [ package-lock.json -nt node_modules/.package-lock.json ]; then
  step npm-install npm ci --no-audit --no-fund
fi
step typescript npx tsc --noEmit
step vitest npx vitest run
step vite-build npx vite build
echo

# --- Rust -------------------------------------------------------------------
echo "== Rust =="
MANIFEST=(--manifest-path src-tauri/Cargo.toml)
step rustfmt cargo fmt "${MANIFEST[@]}" -- --check
step clippy cargo clippy "${MANIFEST[@]}" --all-targets -- -D warnings
step rust-unit cargo test "${MANIFEST[@]}" --lib
# Les tests d'intégration lancent de vrais processus (node, nginx, postgres) :
# exécution séquentielle pour éviter les conflits de ports.
# --launchd : le test du mode service crée puis supprime un agent dans ~/Library/LaunchAgents.
if [ "$DO_LAUNCHD" = 1 ]; then export CIO_TEST_LAUNCHD=1; fi
step rust-integration cargo test "${MANIFEST[@]}" --test integration -- --test-threads=1 --nocapture
if grep -q "test ignoré" "$LOGDIR/rust-integration.log" 2>/dev/null; then
  echo "    ⚠ tests ignorés :"; grep "test ignoré" "$LOGDIR/rust-integration.log" | sed 's/^/      /'
  if [ "$STRICT" = 1 ]; then RESULTS+=("ÉCHEC  tests d'intégration ignorés (--strict)"); FAILED=1; fi
fi
echo

# --- Windows (vérification de compilation croisée) --------------------------
if [ "$DO_WINDOWS" = 1 ]; then
  echo "== Windows (cross-check) =="
  if ! rustup target list --installed 2>/dev/null | grep -q x86_64-pc-windows-msvc; then
    step rustup-target-win rustup target add x86_64-pc-windows-msvc
  fi
  # tauri-build compile les ressources Windows avec llvm-rc ; pour une simple
  # vérification on lui fournit un faux llvm-rc s'il est absent.
  FAKEBIN="$LOGDIR/fakebin"
  if ! command -v llvm-rc >/dev/null; then
    mkdir -p "$FAKEBIN"
    cat > "$FAKEBIN/llvm-rc" <<'STUB'
#!/bin/sh
# Faux llvm-rc : crée seulement le fichier .res demandé (/fo <fichier>).
out=""; prev=""
for a in "$@"; do case "$prev" in /fo|-fo|/FO|-FO) out="$a";; esac; prev="$a"; done
[ -n "$out" ] && : > "$out"
exit 0
STUB
    chmod +x "$FAKEBIN/llvm-rc"
  fi
  step windows-check env PATH="$FAKEBIN:$PATH" cargo clippy "${MANIFEST[@]}" --target x86_64-pc-windows-msvc -- -D warnings
  echo
fi

# --- Build release + test de lancement --------------------------------------
if [ "$DO_BUILD" = 1 ]; then
  echo "== Build release =="
  # Les paquets de mise à jour exigent la clé privée de signature (secret CI) :
  # sans TAURI_SIGNING_PRIVATE_KEY, on construit l'application sans eux.
  if [ -n "${TAURI_SIGNING_PRIVATE_KEY:-}" ]; then
    step tauri-build npx tauri build
  else
    step tauri-build npx tauri build --config '{"bundle":{"createUpdaterArtifacts":false}}'
  fi
  if [ "$(uname)" = Darwin ]; then
    APP="src-tauri/target/release/bundle/macos/CIO Server Manager.app"
    smoke() {
      [ -d "$APP" ] || { echo "bundle absent : $APP"; return 1; }
      ls src-tauri/target/release/bundle/dmg/*.dmg || return 1
      pkill -f "CIO Server Manager.app/Contents/MacOS" 2>/dev/null; sleep 1
      open -n "$APP" || return 1
      sleep 8
      local pid
      pid="$(pgrep -f "CIO Server Manager.app/Contents/MacOS" | head -1)"
      [ -n "$pid" ] || { echo "l'application s'est arrêtée au démarrage"; return 1; }
      echo "application lancée (PID $pid)"
      ps -o rss=,%cpu= -p "$pid" | awk '{printf "RSS %.0f Mo, CPU %s%%\n", $1/1024, $2}'
      # Une seconde instance doit réutiliser la première (single-instance).
      open -n "$APP"; sleep 3
      local n; n="$(pgrep -f "CIO Server Manager.app/Contents/MacOS" | wc -l | tr -d ' ')"
      osascript -e 'quit app "CIO Server Manager"' >/dev/null 2>&1; sleep 3
      pkill -f "CIO Server Manager.app/Contents/MacOS" 2>/dev/null
      [ "$n" = 1 ] || { echo "$n instances en cours (1 attendue)"; return 1; }
    }
    step smoke-launch smoke
  fi
  echo
fi

# --- Résumé -----------------------------------------------------------------
echo "== Résumé =="
printf '%s\n' "${RESULTS[@]}"
if [ "$FAILED" = 0 ]; then echo "✅ Tout est vert."; else echo "❌ Au moins une étape a échoué."; fi
exit "$FAILED"
