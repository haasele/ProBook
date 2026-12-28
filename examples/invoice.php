<?php
// Cited in [[Guide/Citing code]], [[Guide/Running code]]
// Example for the guide: runs in ProBook with php.

/** VAT contained in a gross amount, in cents. */
function vat(int $gross, int $rate = 19): int
{
    return (int) round($gross * $rate / (100 + $rate));
}

printf("VAT included: %.2f €\n", vat(3740) / 100);
