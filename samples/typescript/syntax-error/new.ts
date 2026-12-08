export class Well {
  private depth: number = ;
  draw(bucket: Bucket): Water | null {
    return bucket.lower(this.depth);
  }
}}
