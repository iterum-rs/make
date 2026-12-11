$(shell mkdir -p dd ee; touch dd/libx.a ee/libx.so ee/liby.a dd/liby.so)
$(shell touch libz.a; touch dd/libz.so)
VPATH = dd
x: -lz ; @echo $^
