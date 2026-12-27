# Why is a sorted array faster?

This question shows research effort; it is useful and clear

27,000

Processing a sorted array is faster than processing an unsorted one, because the branch predictor guesses right almost every time.

With random data the guesses fail half of the time, and each wrong guess costs a pipeline flush of many cycles.
