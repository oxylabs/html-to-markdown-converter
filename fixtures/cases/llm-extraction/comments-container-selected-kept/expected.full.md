[Front page](/) | [new](/new) | [ask](/ask)

The new allocator is a welcome change, and, as far as I can tell, the benchmarks in the notes match what I measured on our own services, too.

I would wait, as usual, for the first point release; large runtime changes, in my experience, need a few weeks of real traffic before they settle.

We upgraded last night, on all regions, and memory use dropped by a tenth, roughly, on our busiest machines, without any change to the code.

Does anyone know, by the way, whether the old behaviour can still be selected with a flag, for the services we cannot test, at least not yet?
