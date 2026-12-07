import * as acm from "aws-cdk-lib/aws-certificatemanager";
import * as route53 from "aws-cdk-lib/aws-route53";
import { Construct } from "constructs";

export interface SiteDnsProps {
  /** Apex domain of the existing Route 53 hosted zone, e.g. "anirab.com". */
  readonly domainName: string;
}

/**
 * Looks up the existing hosted zone and issues the CloudFront certificate
 * for the apex and `www.` names, validated through DNS in that zone.
 * The stack must be in us-east-1 for CloudFront to use the certificate (Req 13.3).
 */
export class SiteDns extends Construct {
  public readonly domainName: string;
  public readonly wwwDomainName: string;
  public readonly zone: route53.IHostedZone;
  public readonly certificate: acm.ICertificate;

  constructor(scope: Construct, id: string, props: SiteDnsProps) {
    super(scope, id);
    this.domainName = props.domainName;
    this.wwwDomainName = `www.${props.domainName}`;

    this.zone = route53.HostedZone.fromLookup(this, "Zone", {
      domainName: props.domainName,
    });

    this.certificate = new acm.Certificate(this, "Certificate", {
      domainName: this.domainName,
      subjectAlternativeNames: [this.wwwDomainName],
      validation: acm.CertificateValidation.fromDns(this.zone),
    });
  }
}
