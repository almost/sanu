package audio

/*
#cgo LDFLAGS: -lm
#include <math.h>
static double scale(double value, double factor) { return value * factor * 2; }
*/
import "C"

func Scale(value, factor float64) float64 {
	return float64(C.scale(C.double(value), C.double(factor)))
}
