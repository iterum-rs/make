all: a b c d | o1 o2
x: a b ; @echo x $^ $< $+ $|
y: c | o1 o2 ; @echo y $^ $|
a b c d o1 o2 g1 g2 g3: ; @echo $@
.PHONY: all a b c d o1 o2 g1 g2 g3 x y
