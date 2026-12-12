z=1
all: a := $(z) $$HOME
all: b ::= $(z)
all: c :::= $$(z)
z=2
all: ; @echo '$(a)|$(b)|$(c)' $(flavor a) $(flavor b) $(flavor c)
