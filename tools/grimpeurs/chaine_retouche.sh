#!/bin/bash
cd "$(dirname "$0")"
PY=C:/IAs/ComfyUI/python_embeded/python.exe
for p in "4 2" "5 2" "6 3" "7 2" "8 2" "9 2" "12 2"; do set -- $p; $PY -I poses_retouche.py PB $1 $2 3 3; done
$PY -I poses_retouche.py N 11 2 3 2
echo FINI
