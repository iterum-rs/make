$(info $(origin foo))
foo = 1
bar := $(origin foo)
foo = 2
$(info $(bar) $(origin foo))
all: ; @echo $(origin foo)
all: foo = 3
all: ; @echo $(origin foo)
