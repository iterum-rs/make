define a
endef
$(info [$(a)] $(flavor a) $(origin a))
override define b
1
endef
b = 2
$(info $(b))
export define c
3
endef
all:;@echo $$c
