#!/bin/sh
# Contrôle STATIQUE du Dockerfile Windows (issue #291) : aucun code exécuté pendant la compilation (build.rs,
# macros procédurales, cargo-xwin) ne doit pouvoir toucher au système de fichiers d'une étape qui reçoit un
# secret de SIGNATURE (`--mount=type=secret`, id `signing*` ou `azure_*`, ou sans id). Cette étape doit :
#   - partir d'une image externe épinglée par SHA-256, jamais d'une autre étape ;
#   - n'appeler ni cargo, ni rustc, ni rustup ;
#   - ne reprendre d'une autre étape ou image que `/out/` (COPY --from=builder /out/ /out/), rien par
#     `--mount=…,from=`, et aucun `--mount=type=cache` (le cache est partagé avec les autres étapes).
# Au moins une étape doit recevoir un tel secret, sinon le contrôle ne verrait rien.
#
# Usage : check-etape-secrets.sh <Dockerfile>
set -eu

[ $# -eq 1 ] || { echo "usage : check-etape-secrets.sh <Dockerfile>" >&2; exit 2; }
# Commentaires retirés, puis une instruction par ligne (suites « \ » recollées), espaces réduits.
sed -e '/^[[:space:]]*#/d' "$1" | awk '
  { line = line $0 }
  /\\[[:space:]]*$/ { sub(/\\[[:space:]]*$/, " ", line); next }
  { gsub(/[[:space:]]+/, " ", line); sub(/^ /, "", line); if (line != "") print line; line = "" }
  END { if (line != "") print line }' | awk '
  function bad(message) { problems[stage] = problems[stage] "  " message "\n" }
  { upper = toupper($1); lower = tolower($0) }
  upper == "FROM" {
    stage++; name[stage] = $0
    if ($0 !~ /^[Ff][Rr][Oo][Mm] (--platform=[^ ]+ )?[^ ]+@sha256:[0-9a-f]+( [Aa][Ss] [^ ]+)?$/)
      bad("image de base qui n est pas une image externe épinglée par SHA-256")
    next
  }
  {
    for (f = 1; f <= NF; f++) {
      mount = tolower($f)
      if (mount ~ /^--mount=/ && mount ~ /type=secret/ && (mount ~ /[=,]id=(signing|azure_)/ || mount !~ /[=,]id=/))
        secret[stage] = 1
    }
  }
  lower ~ /--mount=[^ ]*(type=cache|from=)/ { bad("montage partagé : " $0) }
  lower ~ /--from=/ && $0 != "COPY --from=builder /out/ /out/" { bad("copie interdite : " $0) }
  lower ~ /(^|[^a-z0-9_])(cargo|rustc|rustup)([^a-z0-9_.]|$)/ { bad("chaîne Rust appelée : " substr($0, 1, 100)) }
  END {
    for (i = 1; i <= stage; i++) if (secret[i]) {
      seen = 1
      if (problems[i] != "") { printf "étape à secrets non isolée : %s\n%s", name[i], problems[i]; failed = 1 }
    }
    if (!seen) { print "aucune étape ne reçoit de secret de signature : contrôle sans objet"; failed = 1 }
    exit failed
  }' >&2
echo "étape de signature isolée de la compilation"
