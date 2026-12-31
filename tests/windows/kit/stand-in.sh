# tests/windows/kit/stand-in.sh PIDFILE PYTHON -B stand-in.py: starts the stand-in from Git Bash, so it has
# an MSYS pid too, and writes that pid to PIDFILE.
"$2" "$3" "$4" <&0 &
echo $! > "$1"
wait
