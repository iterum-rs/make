all: a b c d
a: ; echo a-loud
b: ; @echo b-silent
c: ; -echo c-ignore; false
d: ; $(info info-d) echo d
.SILENT: b
