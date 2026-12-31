#!/bin/bash
# Numéro de la version : la date du dernier commit, en UTC, à dix minutes près (aammjjhhm).
# Le même code porte donc le même numéro, qu'il soit construit ici ou chez GitHub.
cd "$(dirname "$0")/.."
d=$(TZ=UTC0 git log -1 --date=format-local:%y%m%d%H%M --format=%cd 2>/dev/null || date -u +%y%m%d%H%M)
echo "${d:0:9}"
