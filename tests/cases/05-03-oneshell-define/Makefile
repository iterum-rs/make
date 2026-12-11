.ONESHELL:
define V
echo v1
@echo v2
endef
a:
	$(V)
	echo a \
	@echo b
b:
	@$(V)
	echo end
c:
	echo 1
	@echo 2 \
	  3 \
	  @echo 4
	@
	@echo last
d:
	  echo 1
	   echo 2
	@  echo 3
