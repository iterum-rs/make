$(shell touch -d 2000-01-01 foo.b foo.d; touch -d 2001-01-01 foo.a)
.INTERMEDIATE: foo.b foo.c
%.d: %.c ; @echo mk $@; touch $@
%.c: %.b ; @echo mk $@; touch $@
%.b: %.a ; @echo mk $@; touch $@
