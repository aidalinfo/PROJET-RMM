#!/bin/sh
# Essai d'installation réel dans une image de distribution (étapes test-* du Dockerfile), en root,
# SANS systemd (pas de PID 1 systemd dans une construction d'image) et sans réseau vers les miroirs.
#
# Usage : test-install.sh <deb|rpm> <ID attendu dans /etc/os-release>
#
# Vérifie : installation du paquet, binaire qui démarre, droits des répertoires, inventaire réel
# (distribution, paquets dpkg/rpm), « rmm-agent install » (configuration 0600, jeton jamais en
# argument), démarrage de l'agent et création de sa clé (0600, root), installation d'un paquet par
# le vrai apt-get ou dnf (et refus d'une empreinte fausse), désinstallation et nettoyage (restes
# d'une auto-mise à jour compris).
set -eu
kind=$1
expected_id=$2

step() { printf '\n=== %s\n' "$*"; }
fail() { echo "ÉCHEC : $*" >&2; exit 1; }
mode_owner() { stat -c '%a %U' "$1"; }

. /etc/os-release
[ "$ID" = "$expected_id" ] || fail "distribution $ID, $expected_id attendue"
echo "distribution : $PRETTY_NAME ; glibc : $(ldd --version 2>&1 | head -n 1)"

case "$kind" in
  deb)
    # Les images Docker minimales d'Ubuntu et de Debian excluent /usr/share/doc (dpkg path-exclude) :
    # une machine réelle ne le fait pas. On lève l'exclusion pour contrôler les licences du paquet (issue #257).
    rm -f /etc/dpkg/dpkg.cfg.d/excludes /etc/dpkg/dpkg.cfg.d/docker
    package=$(ls /dist/packages/rmm-agent_*_amd64.deb)
    test_package=$(ls /test-packages/rmm-test-paquet_*_amd64.deb)
    export DEBIAN_FRONTEND=noninteractive
    pkg_install() { apt-get install -y "$1"; }
    pkg_remove() { apt-get remove -y rmm-agent; }
    pkg_purge() { apt-get purge -y "$1"; }
    pkg_installed() { dpkg-query -W -f '${Status}' "$1" 2>/dev/null | grep -q ' installed$'; }
    ;;
  rpm)
    package=$(ls /dist/packages/rmm-agent-*.x86_64.rpm)
    test_package=$(ls /test-packages/rmm-test-paquet-*.x86_64.rpm)
    # Pas de miroir : dnf ne doit rien télécharger (l'agent lance « dnf install -y <fichier> »).
    # Dépôts dans /etc/yum.repos.d (Rocky, AlmaLinux, Fedora 44) ou dans /usr/share/dnf5/repos.d ;
    # l'image Fedora 45 n'en a aucun dans /etc/yum.repos.d.
    for repo in /etc/yum.repos.d/*.repo /usr/share/dnf5/repos.d/*.repo; do
      if [ -f "$repo" ]; then
        sed -i 's/^enabled=1/enabled=0/' "$repo"
        echo "dépôt désactivé : $repo"
      fi
    done
    pkg_install() { dnf install -y "$1"; }
    pkg_remove() { dnf remove -y rmm-agent; }
    pkg_purge() { dnf remove -y "$1"; }
    pkg_installed() { rpm -q "$1" >/dev/null 2>&1; }
    ;;
  *) fail "type de paquet inconnu : $kind" ;;
esac

step "installation de $(basename "$package")"
pkg_install "$package"
pkg_installed rmm-agent || fail "paquet rmm-agent non installé"

step "licences installées (issue #257)"
for file in LICENSE NOTICE COPYRIGHT.txt SOURCE.txt THIRD-PARTY-NOTICES.txt; do
  [ -s "/usr/share/doc/rmm-agent/$file" ] || fail "/usr/share/doc/rmm-agent/$file absent ou vide"
done
grep -q 'GNU AFFERO GENERAL PUBLIC LICENSE' /usr/share/doc/rmm-agent/LICENSE || fail "LICENSE : texte de l'AGPL absent"
grep -q 'SANS AUCUNE GARANTIE' /usr/share/doc/rmm-agent/COPYRIGHT.txt || fail "COPYRIGHT.txt : absence de garantie non mentionnée"
# Source exact : archive du tag (release), archive du commit (dépôt configuré) ou « NON CONFIGUR » ; jamais `<version>`.
! grep -qF '<version>' /usr/share/doc/rmm-agent/SOURCE.txt || fail "SOURCE.txt : version littérale"
grep -Eq '/archive/(refs/tags/v[0-9]+[.][0-9]+[.][0-9]+|[0-9a-f]{40})[.]tar[.]gz|NON CONFIGUR' /usr/share/doc/rmm-agent/SOURCE.txt \
  || fail "SOURCE.txt : ni lien vers le source exact ni mention « non configuré"
grep -q 'NOTICES-TIERCES (composants Rust)' /usr/share/doc/rmm-agent/THIRD-PARTY-NOTICES.txt || fail "notices tierces absentes"
# Le binaire nu les porte aussi : `rmm-agent licences` rend le même texte de licence.
rmm-agent licences > /tmp/licences.txt || fail "rmm-agent licences : échec d'exécution"
grep -q 'GNU AFFERO GENERAL PUBLIC LICENSE' /tmp/licences.txt || fail "rmm-agent licences : texte de l'AGPL absent"
grep -q 'NOTICES-TIERCES (composants Rust)' /tmp/licences.txt || fail "rmm-agent licences : notices tierces absentes"
grep -q '^Commit     : ' /tmp/licences.txt || fail "rmm-agent licences : ligne de commit absente"
grep -Eq '(/archive/|dépôt du source non configuré)' /tmp/licences.txt || fail "rmm-agent licences : lien vers le source (ou mention d'absence de configuration) absent"

step "le binaire démarre"
rmm-agent --help | tee /tmp/help.txt
grep -q 'rmm-agent install' /tmp/help.txt || fail "aide incomplète"
[ "$(mode_owner /usr/bin/rmm-agent)" = "755 root" ] || fail "/usr/bin/rmm-agent : $(mode_owner /usr/bin/rmm-agent)"
[ -f /usr/lib/systemd/system/rmm-agent.service ] || fail "unité systemd absente"
grep -q '^X-KDE-Wayland-Interfaces=.*org_kde_kwin_fake_input' /usr/share/applications/rmm-agent-desktop.desktop \
  || fail "autorisation KWin absente (rmm-agent-desktop.desktop)"
[ "$(mode_owner /var/lib/rmm-agent)" = "700 root" ] || fail "/var/lib/rmm-agent : $(mode_owner /var/lib/rmm-agent)"
[ "$(mode_owner /etc/rmm-agent)" = "700 root" ] || fail "/etc/rmm-agent : $(mode_owner /etc/rmm-agent)"

step "inventaire réel"
rmm-agent inventory > /tmp/inventory.json
head -c 1500 /tmp/inventory.json; echo
grep -q '"family": "linux"' /tmp/inventory.json || fail "famille linux attendue"
grep -q "\"name\": \"$NAME\"" /tmp/inventory.json || fail "nom de distribution $NAME attendu"
grep -q '"name": "rmm-agent"' /tmp/inventory.json || fail "le paquet rmm-agent doit figurer dans les logiciels"
grep -q '"cpu_threads"' /tmp/inventory.json || fail "matériel attendu"

step "le jeton en argument est refusé"
if rmm-agent install --server-url wss://127.0.0.1:9/agent --pin x --token secret 2>/tmp/refus.txt; then
  fail "jeton en argument accepté"
fi
grep -q 'jamais en argument' /tmp/refus.txt || fail "message de refus attendu"

step "rmm-agent install (jeton sur l'entrée standard, --no-start)"
pin=$(printf 'ab%.0s' $(seq 32))
printf 'jeton-essai-42\n' | rmm-agent install --server-url wss://127.0.0.1:9/agent --pin "$pin" \
  --enrollment-token-file - --no-start
[ "$(mode_owner /etc/rmm-agent/agent.toml)" = "600 root" ] || fail "configuration : $(mode_owner /etc/rmm-agent/agent.toml)"
grep -q 'jeton-essai-42' /etc/rmm-agent/agent.toml || fail "jeton absent de la configuration"
if printf 'x\n' | rmm-agent install --server-url wss://h/agent --pin "$pin" --enrollment-token-file - --no-start; then
  fail "seconde installation acceptée"
fi

step "l'agent démarre, crée sa clé et retente la connexion (serveur absent)"
set +e
timeout 5 rmm-agent run > /tmp/run.log 2>&1
rc=$?
set -e
cat /tmp/run.log
[ "$rc" = 124 ] || fail "l'agent s'est arrêté seul (code $rc) au lieu de retenter la connexion"
[ "$(mode_owner /var/lib/rmm-agent/agent.key)" = "600 root" ] || fail "clé : $(mode_owner /var/lib/rmm-agent/agent.key)"
[ "$(wc -c < /var/lib/rmm-agent/agent.key)" = 32 ] || fail "clé de 32 octets attendue"
if grep -q 'jeton-essai-42' /tmp/run.log; then fail "le jeton apparaît dans le journal"; fi

step "installation d'un paquet par l'agent (vrai $kind)"
if rmm-agent install-package --file "$test_package" --sha256 "$(printf '00%.0s' $(seq 32))"; then
  fail "empreinte fausse acceptée"
fi
if pkg_installed rmm-test-paquet; then fail "paquet installé malgré une empreinte fausse"; fi
rmm-agent install-package --file "$test_package" --sha256 "$(sha256sum "$test_package" | cut -d' ' -f1)"
pkg_installed rmm-test-paquet || fail "paquet de test non installé"
[ -f /usr/share/rmm-test-paquet/LISEZMOI ] || fail "contenu du paquet de test absent"
[ -z "$(ls -A /var/cache/rmm-agent/packages)" ] || fail "paquet téléchargé non supprimé"
pkg_purge rmm-test-paquet

step "rmm-agent uninstall : configuration supprimée, identité gardée"
rmm-agent uninstall
[ ! -e /etc/rmm-agent/agent.toml ] || fail "configuration restante"
[ -f /var/lib/rmm-agent/agent.key ] || fail "identité supprimée sans --purge"

step "suppression du paquet (avec les restes d'une auto-mise à jour interrompue, ADR 0007)"
# Candidat et ancien binaire posés par l'auto-mise à jour à côté du binaire du paquet : le
# gestionnaire de paquets ne les connaît pas, le script postremove doit les effacer.
install -m 0755 /usr/bin/rmm-agent /usr/bin/rmm-agent.new
install -m 0755 /usr/bin/rmm-agent /usr/bin/rmm-agent.previous
pkg_remove
[ ! -e /usr/bin/rmm-agent ] || fail "binaire restant"
for leftover in /usr/bin/rmm-agent.new /usr/bin/rmm-agent.previous; do
  [ ! -e "$leftover" ] || fail "$leftover restant après suppression du paquet"
done
[ ! -e /usr/lib/systemd/system/rmm-agent.service ] || fail "unité restante"
[ ! -e /usr/share/applications/rmm-agent-desktop.desktop ] || fail "autorisation KWin restante"
case "$kind" in
  deb)
    [ -f /var/lib/rmm-agent/agent.key ] || fail "« apt-get remove » ne doit pas supprimer l'identité"
    step "purge du paquet"
    apt-get purge -y rmm-agent
    ;;
esac
for path in /etc/rmm-agent /var/lib/rmm-agent /var/cache/rmm-agent; do
  [ ! -e "$path" ] || fail "$path restant après suppression définitive"
done
if pkg_installed rmm-agent; then fail "paquet encore enregistré"; fi

step "OK : $PRETTY_NAME"
