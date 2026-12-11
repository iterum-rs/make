$(info [$(patsubst a\%b,X,a%b ab)][$(patsubst a\%%,X%,a%b ab)][$(patsubst \%%,X%,%b ab)][$(patsubst %\%,X%,b% ab)])
$(info [$(patsubst a\\%,X%,a\b)][$(patsubst a\\\%b,X,a\%b)][$(patsubst %,a\%%,x)][$(patsubst %,a\\%,x)])
$(info [$(filter a\%b,a%b ab)][$(filter-out a\%b,a%b ab)][$(filter a\\%b,a\xb)][$(filter %\%,b% ab)])
$(info [$(subst a\%b,X,a\%b)][$(a\%b:a\%b=Y)])
