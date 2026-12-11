a = x
ifeq ($(a),x)
$(info eq1)
else
$(info ne1)
endif
ifeq "$(a)" 'y'
$(info eq2)
else ifneq ($(a),z)
$(info ne2)
endif
ifdef a
$(info def)
endif
ifndef undefinedvar
$(info undef)
endif
empty =
ifdef empty
$(info wrong)
else
$(info empty is undefined-like)
endif
all: ;
