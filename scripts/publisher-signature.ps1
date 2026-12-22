# The thumbprint must come from the publisher, independently of the payload.
function Assert-PublisherSignature {
    param(
        [Parameter(Mandatory)]$Signature,
        [Parameter(Mandatory)][ValidatePattern('\A[0-9A-Fa-f]{40}\z')][string]$Thumbprint
    )
    if ($Signature.Status -ne 'Valid' -or
        $Signature.SignatureType -ne 'Authenticode' -or
        $Signature.SignerCertificate.Thumbprint -ne $Thumbprint -or
        $null -eq $Signature.TimeStamperCertificate) {
        throw 'A trusted, timestamped Authenticode signature from the approved signer is required.'
    }
}
