$(shell touch -d 2099-01-01 foo.a)
.INTERMEDIATE: foo.b foo.c
%.d: %.c ; @echo mk $@; touch $@
%.c: %.b ; @echo mk $@; touch $@
%.b: %.a ; @echo mk $@; touch $@
