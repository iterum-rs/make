$(shell mkdir -p d; touch -d "2 days ago" d/o d/a; touch c)
$(shell touch -d "3 days ago" c)
VPATH = d
c: o ; @echo rebuild c $^
