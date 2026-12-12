.SECONDEXPANSION:
foo: a1 a2 $$(info n1 [$$<] [$$^]) | o1 $$(info o1 [$$<] [$$^] [$$|])
foo: b1 $$(info n2 [$$<] [$$^] [$$+]) | o2 $$(info o2 [$$<] [$$^] [$$+] [$$|])
foo: ; @echo "[$^] [$|]"
foo: c1 $$(info n3 [$$<] [$$^] [$$+] [$$|] [$$%]) | $$(info o3 [$$|])
$(foreach x,a1 a2 b1 c1 o1 o2,$x):;
