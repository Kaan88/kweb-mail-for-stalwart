#!/bin/sh
# M9 stage 5: test authorities, certificates, OCSP answers and a CRL for core/src/crypto/tests_chain.rs.
# Made with OpenSSL; run again only to remake them (the tests pin their dates to 2027-01-01).
# Usage: sh dev/make_chain_fixtures.sh
set -eu
OUT="$(cd "$(dirname "$0")/.." && pwd)/core/tests/fixtures/chain"
W="$(mktemp -d)"
trap 'rm -rf "$W"' EXIT
mkdir -p "$OUT"
cd "$W"
export MSYS_NO_PATHCONV=1 SAN=none

OCSP_URL="http://127.0.0.1:18765"
CRL_URL="http://127.0.0.1:18766/inter.crl"

mkca() { # name
  mkdir -p "$1/new"; : > "$1/index.txt"; echo 1000 > "$1/serial"; echo 1000 > "$1/crlnumber"
  cat > "$1/ca.cnf" <<EOF
[ca]
default_ca = d
[d]
dir = ./$1
database = \$dir/index.txt
new_certs_dir = \$dir/new
serial = \$dir/serial
crlnumber = \$dir/crlnumber
certificate = ./$1.pem
private_key = ./$1.key
default_md = sha256
policy = p
unique_subject = no
copy_extensions = none
default_crl_days = 36500
[p]
commonName = supplied
emailAddress = optional
[ca_ext]
basicConstraints = critical,CA:TRUE
keyUsage = critical,keyCertSign,cRLSign
subjectKeyIdentifier = hash
authorityKeyIdentifier = keyid
[ca_tls]
basicConstraints = critical,CA:TRUE
keyUsage = critical,keyCertSign,cRLSign
extendedKeyUsage = serverAuth
[ca_nc]
basicConstraints = critical,CA:TRUE
keyUsage = critical,keyCertSign,cRLSign
nameConstraints = permitted;email:example.org
[crl_idp_user]
issuingDistributionPoint = critical,@idp_user
[idp_user]
fullname = URI:$CRL_URL
onlyuser = TRUE
[crl_idp_other]
issuingDistributionPoint = critical,@idp_other
[idp_other]
fullname = URI:http://127.0.0.1:18766/other.crl
[crl_idp_same]
issuingDistributionPoint = critical,@idp_same
[idp_same]
fullname = URI:$CRL_URL
[leaf]
basicConstraints = CA:FALSE
keyUsage = critical,digitalSignature,keyEncipherment
extendedKeyUsage = emailProtection
subjectAltName = email:\${ENV::SAN}
authorityInfoAccess = OCSP;URI:$OCSP_URL
crlDistributionPoints = URI:$CRL_URL
[leaf_crl_only]
basicConstraints = CA:FALSE
keyUsage = critical,digitalSignature
extendedKeyUsage = emailProtection
subjectAltName = email:\${ENV::SAN}
crlDistributionPoints = URI:$CRL_URL
[leaf_tls]
basicConstraints = CA:FALSE
keyUsage = critical,digitalSignature
extendedKeyUsage = serverAuth
subjectAltName = email:\${ENV::SAN}
[leaf_critical]
basicConstraints = CA:FALSE
keyUsage = critical,digitalSignature
extendedKeyUsage = emailProtection
subjectAltName = email:\${ENV::SAN}
1.2.3.4.5 = critical,ASN1:UTF8String:unknown
[ocsp]
basicConstraints = CA:FALSE
keyUsage = critical,digitalSignature
extendedKeyUsage = OCSPSigning
EOF
}

# Root (self-signed) and an intermediate signed by it.
openssl req -x509 -newkey rsa:2048 -nodes -keyout root.key -out root.pem -subj "/CN=Kweb Test Root" \
  -days 36500 -addext "basicConstraints=critical,CA:TRUE" -addext "keyUsage=critical,keyCertSign,cRLSign" 2>/dev/null
mkca root
openssl req -new -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -keyout inter.key -out inter.csr \
  -subj "/CN=Kweb Test Intermediate" 2>/dev/null
openssl ca -batch -config root/ca.cnf -extensions ca_ext -in inter.csr -out inter.pem -notext \
  -startdate 20250101000000Z -enddate 21250101000000Z 2>/dev/null
mkca inter

# Two more intermediates under the root: one for web servers only, one with name constraints.
for ca in tlsca:ca_tls ncca:ca_nc; do
  name=${ca%%:*}; ext=${ca##*:}
  openssl req -new -newkey ec -pkeyopt ec_paramgen_curve:P-256 -nodes -keyout $name.key -out $name.csr     -subj "/CN=Kweb Test $name" 2>/dev/null
  openssl ca -batch -config root/ca.cnf -extensions $ext -in $name.csr -out $name.pem -notext     -startdate 20250101000000Z -enddate 21250101000000Z 2>/dev/null
  mkca $name
done

leaf() { # name ext san start end
  openssl req -new -newkey rsa:2048 -nodes -keyout "$1.key" -out "$1.csr" -subj "/CN=$1" 2>/dev/null
  SAN="$3" openssl ca -batch -config inter/ca.cnf -extensions "$2" -in "$1.csr" -out "$1.pem" -notext \
    -startdate "$4" -enddate "$5" 2>/dev/null
}
leaf good leaf dave@example.org 20250101000000Z 21250101000000Z
leaf expired leaf dave@example.org 20200101000000Z 20210101000000Z
leaf tls leaf_tls dave@example.org 20250101000000Z 21250101000000Z
leaf other leaf someone@example.org 20250101000000Z 21250101000000Z
leaf critical leaf_critical dave@example.org 20250101000000Z 21250101000000Z
leaf revoked leaf dave@example.org 20250101000000Z 21250101000000Z
leaf crlonly leaf_crl_only dave@example.org 20250101000000Z 21250101000000Z
leaf responder ocsp responder 20250101000000Z 21250101000000Z
SAN=x openssl ca -batch -config inter/ca.cnf -revoke revoked.pem -crl_reason keyCompromise 2>/dev/null
SAN=x openssl ca -batch -config inter/ca.cnf -gencrl -out inter.crl.pem 2>/dev/null
for kind in user other same; do
  SAN=x openssl ca -batch -config inter/ca.cnf -gencrl -crlexts crl_idp_$kind -out idp-$kind.pem 2>/dev/null
  openssl crl -in idp-$kind.pem -outform DER -out inter-idp-$kind.crl
done
# Leaves under the two other intermediates.
for pair in viatls:tlsca vianc:ncca; do
  name=${pair%%:*}; ca=${pair##*:}
  openssl req -new -newkey rsa:2048 -nodes -keyout $name.key -out $name.csr -subj "/CN=$name" 2>/dev/null
  SAN=dave@example.org openssl ca -batch -config $ca/ca.cnf -extensions leaf -in $name.csr -out $name.pem -notext     -startdate 20250101000000Z -enddate 21250101000000Z 2>/dev/null
done
openssl crl -in inter.crl.pem -outform DER -out inter.crl

# A stranger's key to sign a false answer.
openssl req -x509 -newkey rsa:2048 -nodes -keyout stranger.key -out stranger.pem -subj "/CN=Stranger" -days 36500 2>/dev/null

ocsp() { # cert out signer key extra...
  c=$1; o=$2; s=$3; k=$4; shift 4
  openssl ocsp -issuer inter.pem -cert "$c.pem" -no_nonce -reqout "$o.req" 2>/dev/null
  openssl ocsp -index inter/index.txt -CA inter.pem -rsigner "$s" -rkey "$k" -reqin "$o.req" -respout "$o.resp" "$@" 2>/dev/null
}
ocsp good ocsp-good responder.pem responder.key -ndays 36500
# The same with the certificate id hashed with SHA-256.
openssl ocsp -issuer inter.pem -sha256 -cert good.pem -no_nonce -reqout sha256.req 2>/dev/null
openssl ocsp -index inter/index.txt -CA inter.pem -rsigner responder.pem -rkey responder.key -reqin sha256.req   -respout ocsp-good-sha256.resp -ndays 36500 2>/dev/null
ocsp revoked ocsp-revoked responder.pem responder.key -ndays 36500
ocsp good ocsp-by-issuer inter.pem inter.key -ndays 36500
ocsp good ocsp-stranger stranger.pem stranger.key -ndays 36500
ocsp good ocsp-stale responder.pem responder.key -nmin 1

# A signed message from the good certificate, carrying the intermediate.
printf 'From: Dave <dave@example.org>\r\nTo: tester@localhost\r\nSubject: chain\r\n' > head.txt
printf 'Content-Type: text/plain\r\n\r\nSigned through an intermediate.\r\n' > body.txt
openssl smime -sign -in body.txt -signer good.pem -inkey good.key -certfile inter.pem -md sha256 \
  -out signed.txt 2>/dev/null
sed 's/\r*$/\r/' signed.txt > signed-crlf.txt
cat head.txt signed-crlf.txt > "$OUT/smime-signed-chain.eml"
openssl smime -sign -in body.txt -signer revoked.pem -inkey revoked.key -certfile inter.pem -md sha256 \
  -out signed-r.txt 2>/dev/null
sed 's/\r*$/\r/' signed-r.txt > signed-r-crlf.txt
printf 'From: Dave <dave@example.org>\r\nTo: tester@localhost\r\nSubject: chain, revoked\r\n' > head-r.txt
cat head-r.txt signed-r-crlf.txt > "$OUT/smime-signed-revoked.eml"

for f in root inter good expired tls other critical revoked crlonly responder stranger tlsca ncca viatls vianc; do cp "$f.pem" "$OUT/"; done
cp good.key "$OUT/good.key"
cp inter-idp-user.crl inter-idp-other.crl inter-idp-same.crl ocsp-good-sha256.resp "$OUT/"
cp inter.crl ocsp-good.req ocsp-good.resp ocsp-revoked.resp ocsp-by-issuer.resp ocsp-stranger.resp ocsp-stale.resp "$OUT/"
# For a live responder (dev/README, Stage 5 checks): index and responder key.
cp inter/index.txt "$OUT/inter-index.txt"; cp responder.key inter.key "$OUT/"
echo "fixtures in $OUT"
