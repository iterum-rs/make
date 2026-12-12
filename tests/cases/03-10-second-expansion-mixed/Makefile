.SECONDEXPANSION:
all: x y z w
V = v1
x:: a $$(V) $$(info x1 [$$<] [$$^] [$$@])
	@echo "x1 $^"
x:: b $$(info x2 [$$<] [$$^])
	@echo "x2 $^"
%.b: %.a $$(info suf [$$*] [$$<] [$$^] [$$@]) $$(V)
	@echo "suf $^"
y.b: y.a
y: y.b
y.a:;
z: $$(shell echo z1 z2) | $$(shell echo zo1)
	@echo "z $^ | $|"
w: $$@2 $$$$@
	@echo "w $^"
w2 $$@ a b v1 z1 z2 zo1:;
Makefile:;
