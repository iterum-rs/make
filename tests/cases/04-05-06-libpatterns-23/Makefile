$(shell mkdir -p dd ee; touch dd/libx.a ee/libx.so ee/liby.a dd/liby.so)
VPATH = ee:dd
x: -lx -ly ; @echo $^
