$(shell touch -d "2001-01-01" a b c d e)
d: c ; @echo make d
c: b e ; @echo make c
b: a ; @echo make b
a: ; @echo make a
e: ; @echo make e
