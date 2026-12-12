export := 1
export += 2
export ?= 3
override !=echo hi
unexport ::= 4
define :::= $$x
$(info [$(export)] [$(override)] [$(unexport)] [$(define)] $(flavor define))
all:;@:
