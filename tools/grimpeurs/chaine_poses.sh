#!/bin/bash
cd "$(dirname "$0")"
for p in "3 2" "4 2" "5 2" "6 3" "7 2" "8 2" "9 2" "10 3" "11 2" "12 2"; do
  set -- $p
  C:/IAs/ComfyUI/python_embeded/python.exe -I poses_cycle.py $1 $2 2
done
echo FINI
