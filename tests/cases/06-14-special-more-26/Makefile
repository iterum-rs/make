$(info [$(.SHELLSTATUS)])
x := $(shell exit 5)
$(info [$(.SHELLSTATUS)])
.SHELLSTATUS = 7
$(info [$(.SHELLSTATUS)])
x := $(shell exit 6)
$(info [$(.SHELLSTATUS)])
all: ; @echo $(.SHELLSTATUS)
