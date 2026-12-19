#!/bin/sh
# Makes the "Juvo Development" code-signing certificate in this Mac's login
# keychain: free, self-signed, for development builds on this Mac only.
# Signing every rebuild with it makes macOS see the same app each time, so a
# keychain "Always Allow" lasts. See docs/TESTING.md.
set -eu
umask 077
NAME="Juvo Development"
if security find-identity -p codesigning | grep -q "\"$NAME\""; then
  echo "$NAME already exists."
  exit 0
fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cat > "$work/cert.cnf" <<CNF
[req]
distinguished_name = dn
x509_extensions = ext
prompt = no
[dn]
CN = $NAME
[ext]
basicConstraints = critical, CA:false
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
subjectKeyIdentifier = hash
CNF
# The system's LibreSSL writes a PKCS#12 file that `security import` reads.
/usr/bin/openssl req -x509 -newkey rsa:2048 -nodes -days 3650 \
  -config "$work/cert.cnf" -keyout "$work/key.pem" -out "$work/cert.pem" 2>/dev/null
P12PASS=$(/usr/bin/openssl rand -hex 16)
export P12PASS
/usr/bin/openssl pkcs12 -export -inkey "$work/key.pem" -in "$work/cert.pem" \
  -name "$NAME" -out "$work/$NAME.p12" -passout env:P12PASS
security import "$work/$NAME.p12" -k "$HOME/Library/Keychains/login.keychain-db" \
  -P "$P12PASS" -T /usr/bin/codesign
echo "Made $NAME. The private key lives only in the login keychain."
