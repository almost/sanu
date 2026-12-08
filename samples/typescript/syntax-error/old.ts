export class Well {
  private depth: number = 12;
  draw(bucket: Bucket): Water {
    return bucket.lower(this.depth);
  }
}
