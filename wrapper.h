/* Headers of the C libraries scop2flop uses, for bindgen. */
#include <stdio.h>

#include <isl/ctx.h>
#include <isl/id.h>
#include <isl/map.h>
#include <isl/mat.h>
#include <isl/point.h>
#include <isl/polynomial.h>
#include <isl/printer.h>
#include <isl/set.h>
#include <isl/space.h>
#include <isl/val.h>

#include <barvinok/isl.h>

#include <osl/osl.h>

#include <clan/clan.h>

#ifdef SCOP2FLOP_HAVE_PET
#include <pet.h>
#endif
