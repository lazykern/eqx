#!/bin/sh
set -eu
ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT_DIR"

if security find-identity -p codesigning | grep -q "eqx-dev"; then
  echo "eqx-dev certificate already exists in login keychain"
  exit 0
fi

mkdir -p .sign
openssl req -x509 -newkey rsa:2048 -keyout .sign/k.pem -out .sign/c.pem -days 3650 -nodes \
  -subj "/CN=eqx-dev" \
  -addext keyUsage=critical,digitalSignature \
  -addext extendedKeyUsage=critical,codeSigning 2>/dev/null
/usr/bin/openssl pkcs12 -export -inkey .sign/k.pem -in .sign/c.pem -out .sign/eqx-dev.p12 -passout pass:eqx
security import .sign/eqx-dev.p12 -k "$HOME/Library/Keychains/login.keychain-db" -P eqx -T /usr/bin/codesign
echo "created and imported eqx-dev certificate"
