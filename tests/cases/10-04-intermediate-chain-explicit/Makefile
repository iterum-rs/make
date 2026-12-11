$(shell touch -d 2099-01-01 foo.a)
.INTERMEDIATE: foo.b foo.c
foo.d: foo.c ; @echo mk $@; touch $@
foo.c: foo.b ; @echo mk $@; touch $@
foo.b: foo.a ; @echo mk $@; touch $@
