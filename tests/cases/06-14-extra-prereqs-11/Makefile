all: foo ; @echo all
foo:: ; @echo dc1 $^
foo:: x ; @echo dc2 $^
x: ; @echo x
foo: .EXTRA_PREREQS = y
y: ; @echo y
