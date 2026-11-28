#!/bin/bash
# Pour chaque grimpeur : pose assise detouree, clips du cycle (c1, c2, 3 variantes de c3), puis montee->assise et pause assise.
cd "$(dirname "$0")"
PY=C:/IAs/ComfyUI/python_embeded/python.exe
for n in 3 4 5 6 7 8 9 10 11 12; do
  $PY -I propre.py $n 10 1
  read nn pg pb <<< $($PY -I -c "import sys; sys.path.insert(0, '.'); from choisies import CHOIX; print(*CHOIX[$n])")
  $PY -I cycle3.py $n 9 $pg $pb 3
  $PY -I serie.py $n 10
  echo "GRIMPEUR $n FINI"
done
echo FINI
