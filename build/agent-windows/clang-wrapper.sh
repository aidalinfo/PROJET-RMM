#!/bin/sh
# Pilote `clang` de l'image de construction (installé devant LLVM dans le PATH).
#
# Pour aarch64-pc-windows-msvc, `ring` impose le pilote GNU `clang` au lieu de `clang-cl` (son
# build.rs : « On Windows AArch64 we currently must use Clang »), mais cargo-xwin lui transmet les
# répertoires d'en-têtes de la CRT et du SDK au format `clang-cl` (« /imsvc <dir> »), que le pilote
# GNU prend pour des fichiers. On les traduit en « -isystem <dir> ».
#
# cargo-xwin crée aussi un lien `clang-cl` vers le premier `clang` du PATH, donc vers ce script :
# appelé sous ce nom, il appelle clang en mode `cl` sans rien changer d'autre.
set -eu
llvm_bin=${LLVM_BIN:?LLVM_BIN non défini}
case "$(basename "$0")" in
  clang-cl*) exec "$llvm_bin/clang" --driver-mode=cl "$@" ;;
esac
pending=""
for arg do
  shift
  if [ -n "$pending" ]; then
    set -- "$@" -isystem "$arg"
    pending=""
  elif [ "$arg" = "/imsvc" ]; then
    pending=1
  else
    set -- "$@" "$arg"
  fi
done
exec "$llvm_bin/clang" "$@"
