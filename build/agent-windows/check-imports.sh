#!/bin/sh
# Contrôle de la table d'imports d'un rmm-agent.exe (issue #44) : chaque DLL importée doit figurer
# dans la liste blanche (imports-autorisees.txt, casse ignorée), sinon l'agent ne démarrerait pas sur
# l'édition de Windows qui n'a pas cette DLL (Windows Server Core, Windows N). La CRT redistribuable
# (vcruntime, msvcp, ucrtbase, api-ms-win-crt-*) est refusée avec un message à part : la CRT doit
# être liée statiquement (+crt-static).
#
# Usage : check-imports.sh <liste des DLL importées, une par ligne> [liste blanche]
#   (la liste vient de `llvm-readobj --coff-imports <exe> | sed -n 's/^ *Name: //p'`)
set -eu

imports=${1:-}
allowed=${2:-$(dirname "$0")/imports-autorisees.txt}
fail() { echo "check-imports : $*" >&2; exit 1; }
[ -n "$imports" ] && [ -f "$imports" ] && [ -r "$imports" ] || fail "usage : check-imports.sh <imports> [liste blanche]"
[ -r "$allowed" ] || fail "liste blanche illisible : $allowed"

normalized_allowed=$(grep -v '^[[:space:]]*#' "$allowed" | tr -d ' \t\r' | grep -v '^$' | tr '[:upper:]' '[:lower:]' | sort -u)
normalized_imports=$(tr -d ' \t\r' < "$imports" | grep -v '^$' | tr '[:upper:]' '[:lower:]' | sort -u || true)
[ -n "$normalized_allowed" ] || fail "liste blanche vide : $allowed"
[ -n "$normalized_imports" ] || fail "aucune DLL importée lue dans $imports (sortie de llvm-readobj vide ?)"

crt=$(printf '%s\n' "$normalized_imports" | grep -E '^(vcruntime|msvcp|ucrtbase|api-ms-win-crt-)' || true)
[ -z "$crt" ] || fail "dépend encore de la CRT redistribuable : $(echo "$crt" | tr '\n' ' ')"

refused=$(printf '%s\n' "$normalized_imports" | grep -vxF "$normalized_allowed" || true)
if [ -n "$refused" ]; then
  fail "DLL importée(s) hors de la liste blanche ($allowed) : $(echo "$refused" | tr '\n' ' ')
Absente(s) de Windows Server Core ou Windows N, elle(s) empêcherai(en)t l'agent de démarrer
(STATUS_DLL_NOT_FOUND, issue #44) : la charger à la demande (crates/agent-windows/src/system_dll.rs),
ou prouver sa présence sur Server Core avant de l'ajouter à la liste."
fi
echo "check-imports : $(printf '%s\n' "$normalized_imports" | wc -l | tr -d ' ') DLL importées, toutes autorisées"
