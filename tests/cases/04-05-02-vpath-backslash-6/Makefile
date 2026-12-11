$(shell mkdir -p q; touch 'q/a%b' 'q/aXb' 'q/a\b' 'q/a\\b' 'q/a\\\b' 'q/a\\\\b')
vpath a\\\\\\%b q
g1: a%b ; @echo $@ ok
g2: aXb ; @echo $@ ok
g3: a\b ; @echo $@ ok
g4: a\\b ; @echo $@ ok
g5: a\\\b ; @echo $@ ok
g6: a\\\\b ; @echo $@ ok
