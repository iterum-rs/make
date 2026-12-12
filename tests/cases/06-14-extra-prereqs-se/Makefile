.EXTRA_PREREQS = ep1
.SECONDEXPANSION:
s: $$(.EXTRA_PREREQS) x
s: .EXTRA_PREREQS = ep2
s: ; @echo s: $^ [$<]
ep1 ep2 x: ; @echo make $@
