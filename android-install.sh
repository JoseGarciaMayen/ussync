#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")"

# Compila e instala la APK de depuración en el primer móvil autorizado por ADB.
# Detecta JDK 17 y Android SDK de forma portable. Si tu instalación está en otro
# sitio, exporta JAVA_HOME / ANDROID_HOME (o ANDROID_SDK_ROOT) antes de ejecutar.

java_major() {
  "$1/bin/java" -version 2>&1 | sed -nE 's/.*version "([0-9]+).*/\1/p' | head -n1
}

detect_java_home() {
  local candidates=() dir
  [[ -n "${JAVA_HOME:-}" ]] && candidates+=("$JAVA_HOME")

  if command -v java >/dev/null 2>&1; then
    dir="$(dirname "$(dirname "$(readlink -f "$(command -v java)")")")"
    candidates+=("$dir")
  fi

  for dir in \
    /usr/lib/jvm/java-17-openjdk-amd64 \
    /usr/lib/jvm/java-17-openjdk \
    /usr/lib/jvm/openjdk-17 \
    /opt/android-studio/jbr \
    "$HOME/android-studio/jbr" \
    "$HOME/.local/opt/jdk-17" \
    "$HOME"/.jdks/*17*; do
    [[ -d "$dir" ]] && candidates+=("$dir")
  done

  local want
  # Preferimos JDK 17 (el que fija el proyecto); si no hay, cualquiera >= 17.
  for want in 17 999; do
    for dir in "${candidates[@]}"; do
      [[ -x "$dir/bin/java" ]] || continue
      local major
      major="$(java_major "$dir")"
      [[ -n "$major" ]] || continue
      if (( want == 17 )); then
        (( major == 17 )) && { printf '%s' "$dir"; return 0; }
      else
        (( major >= 17 )) && { printf '%s' "$dir"; return 0; }
      fi
    done
  done
  return 1
}

detect_android_sdk() {
  local candidates=() dir local_sdk=""

  if [[ -f local.properties ]]; then
    local_sdk="$(sed -nE 's/^[[:space:]]*sdk\.dir[[:space:]]*=[[:space:]]*(.*)$/\1/p' local.properties | head -n1)"
  fi

  [[ -n "${ANDROID_SDK_ROOT:-}" ]] && candidates+=("$ANDROID_SDK_ROOT")
  [[ -n "${ANDROID_HOME:-}" ]] && candidates+=("$ANDROID_HOME")
  [[ -n "$local_sdk" ]] && candidates+=("$local_sdk")

  for dir in \
    "$PWD/Android/Sdk" \
    "$HOME/Android/Sdk" \
    "$HOME/Android/sdk" \
    "$HOME/.local/share/android-sdk" \
    "$HOME/Library/Android/sdk" \
    /usr/lib/android-sdk \
    /opt/android-sdk; do
    candidates+=("$dir")
  done

  for dir in "${candidates[@]}"; do
    if [[ -x "$dir/platform-tools/adb" ]]; then
      printf '%s' "$dir"
      return 0
    fi
  done
  return 1
}

if ! JAVA_HOME="$(detect_java_home)"; then
  cat >&2 <<'EOF'
No se encontró un JDK 17 o superior.
Instala uno (por ejemplo: sudo apt install openjdk-17-jdk) o exporta JAVA_HOME:
  export JAVA_HOME=/ruta/a/tu/jdk-17
EOF
  exit 1
fi
export JAVA_HOME

if ! ANDROID_SDK_ROOT="$(detect_android_sdk)"; then
  cat >&2 <<'EOF'
No se encontró el Android SDK (plataformas 35 + platform-tools).
Instálalo con Android Studio o los command-line tools, o exporta:
  export ANDROID_HOME=$HOME/Android/Sdk
EOF
  exit 1
fi
export ANDROID_HOME="$ANDROID_SDK_ROOT"

# local.properties es local y está ignorado por git: lo generamos si falta o no
# apunta a un SDK utilizable, para que cualquier persona pueda construir el proyecto.
if [[ ! -f local.properties ]] || ! grep -qxF "sdk.dir=$ANDROID_SDK_ROOT" local.properties; then
  printf 'sdk.dir=%s\n' "$ANDROID_SDK_ROOT" > local.properties
fi

ADB="$ANDROID_SDK_ROOT/platform-tools/adb"

devices="$("$ADB" devices | awk 'NR > 1 && $2 == "device" { print $1 }')"
if [[ -z "$devices" ]]; then
  echo "No hay un móvil autorizado. Conéctalo por USB, activa Depuración USB y acepta el aviso." >&2
  exit 1
fi

./gradlew installDebug --console=plain
echo "USSync se ha instalado en: $devices"
