$(shell mkdir -p d; touch -d "2 days ago" d/o d/a; touch c)
VPATH = d
o2: o a ; @echo "o2 $@ $^ $?"
o: a ; @echo "o $@"
